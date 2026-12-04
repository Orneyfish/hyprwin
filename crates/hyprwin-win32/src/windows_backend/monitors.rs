//! Multi-monitor enumeration (`EnumDisplayMonitors`, `QueryDisplayConfig`, `GetDpiForMonitor`)
//! and desktop work-area updates (`SPI_SETWORKAREA`).

use std::collections::HashMap;
use std::mem::size_of;
use std::ptr;

use hyprwin_core::{ConnectedMonitor, MonitorId, PhysicalRect};

use crate::PlatformError;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
    QueryDisplayConfig,
};
use windows::Win32::Foundation::{BOOL, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW,
    HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_SETWORKAREA, SPIF_SENDCHANGE, SystemParametersInfoW,
};
use windows::core::PCWSTR;

use super::{from_wide_null, map_win32_error};

#[derive(Debug, Clone)]
struct DisplayConfigMatch {
    id: MonitorId,
    friendly_name: String,
    is_internal: bool,
    refresh_mhz: u32,
}

#[derive(Debug, Clone)]
struct RawGdiMonitor {
    hmonitor: isize,
    gdi_name: String,
    rect: PhysicalRect,
    fallback_refresh_mhz: u32,
    dpi_scale: f32,
}

/// Enumerates active displays combining `EnumDisplayMonitors`, `QueryDisplayConfig`,
/// and per-monitor `GetDpiForMonitor`.
///
/// # Errors
/// Returns [`PlatformError::SystemError`] if `EnumDisplayMonitors` or `QueryDisplayConfig` fails.
pub fn enumerate_monitors() -> Result<Vec<ConnectedMonitor>, PlatformError> {
    let config_by_gdi = query_display_config_map()?;
    let mut raw_monitors: Vec<RawGdiMonitor> = Vec::new();
    let lparam = LPARAM(ptr::from_mut(&mut raw_monitors) as isize);

    // SAFETY: `enum_monitor_proc` expects `lparam` to point to a live `Vec<RawGdiMonitor>` for
    // the synchronous duration of `EnumDisplayMonitors`.
    let ok = unsafe { EnumDisplayMonitors(None::<&HDC>, None, Some(enum_monitor_proc), lparam) };
    if !ok.as_bool() {
        return Err(PlatformError::SystemError(
            "EnumDisplayMonitors failed".to_string(),
        ));
    }

    let mut monitors = Vec::with_capacity(raw_monitors.len());
    for raw in raw_monitors {
        let matched = config_by_gdi.get(&raw.gdi_name);
        let id = matched.map_or_else(
            || MonitorId(u64::try_from(raw.hmonitor).unwrap_or(0)),
            |cfg| cfg.id,
        );
        let name = matched
            .filter(|cfg| !cfg.friendly_name.is_empty())
            .map_or_else(|| raw.gdi_name.clone(), |cfg| cfg.friendly_name.clone());
        let is_internal = matched.is_some_and(|cfg| cfg.is_internal);
        let refresh_mhz = matched
            .filter(|cfg| cfg.refresh_mhz > 0)
            .map_or(raw.fallback_refresh_mhz, |cfg| cfg.refresh_mhz);

        monitors.push(ConnectedMonitor {
            id,
            name,
            is_internal,
            width: raw.rect.width,
            height: raw.rect.height,
            refresh_mhz,
            dpi_scale: raw.dpi_scale,
        });
    }

    Ok(monitors)
}

/// Updates the active desktop work area (`SPI_SETWORKAREA`) for `AppBar` / shell bar spacing.
///
/// # Errors
/// Returns [`PlatformError::SystemError`] if `SystemParametersInfoW` fails.
pub fn set_work_area(_monitor: MonitorId, area: PhysicalRect) -> Result<(), PlatformError> {
    let mut rect = RECT {
        left: area.x,
        top: area.y,
        right: area.right(),
        bottom: area.bottom(),
    };
    // SAFETY: `rect` is a valid stack `RECT` passed for the duration of `SystemParametersInfoW`
    // with `SPI_SETWORKAREA`, which expects a `*mut RECT` as `pvparam`.
    unsafe {
        SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            Some(ptr::from_mut(&mut rect).cast()),
            SPIF_SENDCHANGE,
        )
    }
    .map_err(|err| map_win32_error("SystemParametersInfoW(SPI_SETWORKAREA)", &err))
}

fn query_display_config_map() -> Result<HashMap<String, DisplayConfigMatch>, PlatformError> {
    let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = Vec::new();
    let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = Vec::new();

    for _attempt in 0..4 {
        let mut path_count: u32 = 0;
        let mut mode_count: u32 = 0;
        // SAFETY: `path_count` and `mode_count` are valid out-pointers on the stack.
        let size_err = unsafe {
            GetDisplayConfigBufferSizes(
                QDC_ONLY_ACTIVE_PATHS,
                &raw mut path_count,
                &raw mut mode_count,
            )
        };
        if size_err != ERROR_SUCCESS {
            return Err(PlatformError::SystemError(format!(
                "GetDisplayConfigBufferSizes failed with code {}",
                size_err.0
            )));
        }

        paths.resize(path_count as usize, DISPLAYCONFIG_PATH_INFO::default());
        modes.resize(mode_count as usize, DISPLAYCONFIG_MODE_INFO::default());

        // SAFETY: `paths` and `modes` are allocated with at least `path_count` and `mode_count`
        // elements matching the counts passed to `QueryDisplayConfig`.
        let query_err = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &raw mut path_count,
                paths.as_mut_ptr(),
                &raw mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if query_err == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if query_err != ERROR_SUCCESS {
            return Err(PlatformError::SystemError(format!(
                "QueryDisplayConfig failed with code {}",
                query_err.0
            )));
        }
        paths.truncate(path_count as usize);
        break;
    }

    let mut map = HashMap::with_capacity(paths.len());
    for path in &paths {
        let Some(gdi_name) = query_source_gdi_name(path) else {
            continue;
        };
        let friendly_name = query_target_friendly_name(path).unwrap_or_default();
        let is_internal = matches!(
            path.targetInfo.outputTechnology,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
        );
        let refresh_mhz = rational_to_millihertz(
            path.targetInfo.refreshRate.Numerator,
            path.targetInfo.refreshRate.Denominator,
        );
        let id = compose_monitor_id(path);
        map.insert(
            gdi_name,
            DisplayConfigMatch {
                id,
                friendly_name,
                is_internal,
                refresh_mhz,
            },
        );
    }

    Ok(map)
}

fn query_source_gdi_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<String> {
    let mut source_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: u32::try_from(size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>()).ok()?,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        viewGdiDeviceName: [0; 32],
    };
    // SAFETY: `source_name.header` has the exact `size` and `type` expected by
    // `DisplayConfigGetDeviceInfo` for `DISPLAYCONFIG_SOURCE_DEVICE_NAME`.
    let status = unsafe { DisplayConfigGetDeviceInfo(&raw mut source_name.header) };
    if status != 0 {
        return None;
    }
    let name = from_wide_null(&source_name.viewGdiDeviceName);
    if name.is_empty() { None } else { Some(name) }
}

fn query_target_friendly_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<String> {
    let mut target_name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: u32::try_from(size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>()).ok()?,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    // SAFETY: `target_name.header` has the exact `size` and `type` expected by
    // `DisplayConfigGetDeviceInfo` for `DISPLAYCONFIG_TARGET_DEVICE_NAME`.
    let status = unsafe { DisplayConfigGetDeviceInfo(&raw mut target_name.header) };
    if status != 0 {
        return None;
    }
    Some(from_wide_null(&target_name.monitorFriendlyDeviceName))
}

fn compose_monitor_id(path: &DISPLAYCONFIG_PATH_INFO) -> MonitorId {
    let adapter_mix = (u64::from(path.targetInfo.adapterId.LowPart) << 32)
        ^ (u64::from(path.targetInfo.adapterId.HighPart.cast_unsigned()) << 16);
    MonitorId(adapter_mix | u64::from(path.targetInfo.id))
}

fn rational_to_millihertz(numerator: u32, denominator: u32) -> u32 {
    if denominator == 0 {
        return 60_000;
    }
    let mhz = u64::from(numerator).saturating_mul(1000) / u64::from(denominator);
    u32::try_from(mhz).unwrap_or(60_000)
}

unsafe extern "system" fn enum_monitor_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _clip_rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let out_ptr = lparam.0 as *mut Vec<RawGdiMonitor>;
    if out_ptr.is_null() {
        return BOOL(0);
    }

    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = u32::try_from(size_of::<MONITORINFOEXW>()).unwrap_or(0);
    // SAFETY: `hmonitor` was provided by `EnumDisplayMonitors` and `info.monitorInfo.cbSize`
    // matches `size_of::<MONITORINFOEXW>()`.
    let got_info = unsafe { GetMonitorInfoW(hmonitor, &raw mut info.monitorInfo) };
    if !got_info.as_bool() {
        return BOOL(1);
    }

    let rc = info.monitorInfo.rcMonitor;
    let width = rc.right.saturating_sub(rc.left).unsigned_abs();
    let height = rc.bottom.saturating_sub(rc.top).unsigned_abs();
    let gdi_name = from_wide_null(&info.szDevice);

    let mut dpi_x: u32 = 96;
    let mut dpi_y: u32 = 96;
    // SAFETY: `hmonitor` is valid and `dpi_x` / `dpi_y` are stack-allocated out-pointers.
    let dpi_ok =
        unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y) };
    let dpi_scale = if dpi_ok.is_ok() && dpi_x > 0 {
        let clamped = u16::try_from(dpi_x).unwrap_or(96);
        f32::from(clamped) / 96.0
    } else {
        1.0
    };

    let mut devmode = DEVMODEW {
        dmSize: u16::try_from(size_of::<DEVMODEW>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: `info.szDevice` is NUL-terminated UTF-16 and `devmode.dmSize` is initialized.
    let has_mode = unsafe {
        EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &raw mut devmode,
        )
    };
    let fallback_refresh_mhz = if has_mode.as_bool() && devmode.dmDisplayFrequency > 0 {
        devmode.dmDisplayFrequency.saturating_mul(1000)
    } else {
        60_000
    };

    // SAFETY: `out_ptr` points to the caller's live `Vec<RawGdiMonitor>` for the duration of
    // this synchronous `EnumDisplayMonitors` callback on the calling thread.
    let out = unsafe { &mut *out_ptr };
    out.push(RawGdiMonitor {
        hmonitor: hmonitor.0 as isize,
        gdi_name,
        rect: PhysicalRect::new(rc.left, rc.top, width, height),
        fallback_refresh_mhz,
        dpi_scale,
    });
    BOOL(1)
}
