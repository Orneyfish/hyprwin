//! `DWM` window cloaking, extended frame border calculation, native rounded borders,
//! and non-blocking `BeginDeferWindowPos` / `SWP_ASYNCWINDOWPOS` placement.

use std::mem::size_of;
use std::ptr;

use hyprwin_core::{Insets, PhysicalRect, WindowId};

use crate::PlatformError;
use windows::Win32::Foundation::{BOOL, HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_CLOAKED_SHELL, DWM_WINDOW_CORNER_PREFERENCE, DWMWA_BORDER_COLOR, DWMWA_CLOAK,
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, DeferWindowPos, EndDeferWindowPos, GetWindowRect, IsHungAppWindow,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER,
};

use super::{hwnd_from_id, map_win32_window_error};

/// Sets or clears `DWMWA_CLOAK` on `id`.
///
/// # Errors
/// Returns [`PlatformError::AccessDenied`] on UIPI denial, [`PlatformError::WindowNotFound`]
/// if the window no longer exists, or [`PlatformError::SystemError`] on other `DWM` failures.
pub fn set_window_cloaked(id: WindowId, cloaked: bool) -> Result<(), PlatformError> {
    let hwnd = hwnd_from_id(id)?;
    let val = BOOL::from(cloaked);
    let size = u32::try_from(size_of::<BOOL>()).unwrap_or(4);
    // SAFETY: `val` is a stack `BOOL` matching `DWMWA_CLOAK`'s expected 4-byte `BOOL` payload.
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, ptr::from_ref(&val).cast(), size) }
        .map_err(|err| map_win32_window_error(id, &err))
}

/// Returns `true` when `DWMWA_CLOAKED` reports `DWM_CLOAKED_SHELL` (Windows-owned suspended UWP ghost).
///
/// # Errors
/// Returns [`PlatformError`] if `DwmGetWindowAttribute` fails for `id`.
pub fn is_cloaked_by_shell(id: WindowId) -> Result<bool, PlatformError> {
    let hwnd = hwnd_from_id(id)?;
    let mut cloaked_flags: u32 = 0;
    let size = u32::try_from(size_of::<u32>()).unwrap_or(4);
    // SAFETY: `cloaked_flags` is a writable stack `u32` matching `DWMWA_CLOAKED`'s `DWORD` output.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            ptr::from_mut(&mut cloaked_flags).cast(),
            size,
        )
    }
    .map_err(|err| map_win32_window_error(id, &err))?;

    Ok((cloaked_flags & DWM_CLOAKED_SHELL) != 0)
}

/// Computes the invisible `Win32` shadow border [`Insets`] as the delta between
/// `GetWindowRect` and `DWMWA_EXTENDED_FRAME_BOUNDS`.
///
/// # Errors
/// Returns [`PlatformError`] if `GetWindowRect` or `DwmGetWindowAttribute` fails.
pub fn compute_frame_insets(id: WindowId) -> Result<Insets, PlatformError> {
    let hwnd = hwnd_from_id(id)?;
    let mut outer = RECT::default();
    // SAFETY: `outer` is a valid writable `RECT` on the stack.
    unsafe { GetWindowRect(hwnd, &raw mut outer) }
        .map_err(|err| map_win32_window_error(id, &err))?;

    let mut extended = RECT::default();
    let size = u32::try_from(size_of::<RECT>()).unwrap_or(16);
    // SAFETY: `extended` is a valid writable `RECT` matching `DWMWA_EXTENDED_FRAME_BOUNDS`.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            ptr::from_mut(&mut extended).cast(),
            size,
        )
    }
    .map_err(|err| map_win32_window_error(id, &err))?;

    let top = u32::try_from(extended.top.saturating_sub(outer.top).max(0)).unwrap_or(0);
    let right = u32::try_from(outer.right.saturating_sub(extended.right).max(0)).unwrap_or(0);
    let bottom = u32::try_from(outer.bottom.saturating_sub(extended.bottom).max(0)).unwrap_or(0);
    let left = u32::try_from(extended.left.saturating_sub(outer.left).max(0)).unwrap_or(0);

    Ok(Insets::new(top, right, bottom, left))
}

/// Returns the visible `DWMWA_EXTENDED_FRAME_BOUNDS` rectangle in physical virtual-screen coordinates.
///
/// # Errors
/// Returns [`PlatformError`] if `DwmGetWindowAttribute` fails.
pub fn extended_frame_rect(id: WindowId) -> Result<PhysicalRect, PlatformError> {
    let hwnd = hwnd_from_id(id)?;
    let mut extended = RECT::default();
    let size = u32::try_from(size_of::<RECT>()).unwrap_or(16);
    // SAFETY: `extended` is a valid writable `RECT` matching `DWMWA_EXTENDED_FRAME_BOUNDS`.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            ptr::from_mut(&mut extended).cast(),
            size,
        )
    }
    .map_err(|err| map_win32_window_error(id, &err))?;

    Ok(PhysicalRect::new(
        extended.left,
        extended.top,
        extended.right.saturating_sub(extended.left).unsigned_abs(),
        extended.bottom.saturating_sub(extended.top).unsigned_abs(),
    ))
}

/// Applies native Windows 11 rounded corners (`DWMWCP_ROUND`) via `DWMWA_WINDOW_CORNER_PREFERENCE`.
///
/// # Errors
/// Returns [`PlatformError`] if `DwmSetWindowAttribute` fails.
pub fn set_window_rounded_corners(id: WindowId) -> Result<(), PlatformError> {
    let hwnd = hwnd_from_id(id)?;
    let pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
    let size = u32::try_from(size_of::<DWM_WINDOW_CORNER_PREFERENCE>()).unwrap_or(4);
    // SAFETY: `pref` is a 4-byte `DWM_WINDOW_CORNER_PREFERENCE` value expected by
    // `DWMWA_WINDOW_CORNER_PREFERENCE`.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            ptr::from_ref(&pref).cast(),
            size,
        )
    }
    .map_err(|err| map_win32_window_error(id, &err))
}

/// Sets the native `DWM` border color (`DWMWA_BORDER_COLOR`) using a Win32 `COLORREF` (`0x00BBGGRR`).
///
/// # Errors
/// Returns [`PlatformError`] if `DwmSetWindowAttribute` fails.
pub fn set_window_border_color(id: WindowId, colorref: u32) -> Result<(), PlatformError> {
    let hwnd = hwnd_from_id(id)?;
    let size = u32::try_from(size_of::<u32>()).unwrap_or(4);
    // SAFETY: `colorref` is a 4-byte `COLORREF` (`u32`) expected by `DWMWA_BORDER_COLOR`.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            ptr::from_ref(&colorref).cast(),
            size,
        )
    }
    .map_err(|err| map_win32_window_error(id, &err))
}

/// Converts `(r, g, b)` bytes into a Win32 `COLORREF` (`0x00BBGGRR`).
pub const fn rgb_to_colorref(r: u8, g: u8, b: u8) -> u32 {
    ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
}

/// Returns `true` when `IsHungAppWindow` reports that the owning thread is unresponsive.
///
/// # Errors
/// Returns [`PlatformError::WindowNotFound`] if `id` cannot be converted to a valid `HWND`.
pub fn is_hung_window(id: WindowId) -> Result<bool, PlatformError> {
    let hwnd = hwnd_from_id(id)?;
    // SAFETY: `hwnd` is a non-null handle validated by `hwnd_from_id`.
    Ok(unsafe { IsHungAppWindow(hwnd) }.as_bool())
}

/// Atomically repositions non-hung windows via `BeginDeferWindowPos` / `DeferWindowPos` /
/// `EndDeferWindowPos` with `SWP_ASYNCWINDOWPOS`.
///
/// Hung windows (`IsHungAppWindow`) are skipped cleanly so they never stall the compositor thread.
///
/// # Errors
/// Returns [`PlatformError::AccessDenied`] on UIPI denial or [`PlatformError::SystemError`] if
/// `BeginDeferWindowPos`, `DeferWindowPos`, or `EndDeferWindowPos` fails.
pub fn apply_window_rects(placements: &[(WindowId, PhysicalRect)]) -> Result<(), PlatformError> {
    let mut responsive: Vec<(WindowId, HWND, PhysicalRect)> = Vec::with_capacity(placements.len());
    for &(id, rect) in placements {
        let hwnd = hwnd_from_id(id)?;
        // SAFETY: `hwnd` is non-null; `IsHungAppWindow` checks responsiveness without blocking.
        if unsafe { IsHungAppWindow(hwnd) }.as_bool() {
            continue;
        }
        responsive.push((id, hwnd, rect));
    }

    if responsive.is_empty() {
        return Ok(());
    }

    let count = i32::try_from(responsive.len()).unwrap_or(i32::MAX);
    // SAFETY: `count > 0` allocates an internal multiple-window-position structure (`HDWP`).
    let mut hdwp = unsafe { BeginDeferWindowPos(count) }
        .map_err(|err| PlatformError::SystemError(format!("BeginDeferWindowPos: {err}")))?;

    let flags = SWP_ASYNCWINDOWPOS | SWP_NOZORDER | SWP_NOACTIVATE;
    for (id, hwnd, rect) in responsive {
        let width = i32::try_from(rect.width).unwrap_or(i32::MAX);
        let height = i32::try_from(rect.height).unwrap_or(i32::MAX);
        // SAFETY: `hdwp` is a valid `HDWP` from `BeginDeferWindowPos` / previous `DeferWindowPos`.
        // Per Win32 contract, if `DeferWindowPos` returns an error, the `HDWP` is already freed.
        hdwp = unsafe {
            DeferWindowPos(
                hdwp,
                hwnd,
                None::<&HWND>,
                rect.x,
                rect.y,
                width,
                height,
                flags,
            )
        }
        .map_err(|err| map_win32_window_error(id, &err))?;
    }

    // SAFETY: `hdwp` is valid and all `DeferWindowPos` calls succeeded; `EndDeferWindowPos`
    // commits the batch asynchronously (`SWP_ASYNCWINDOWPOS`) and releases `hdwp`.
    unsafe { EndDeferWindowPos(hdwp) }
        .map_err(|err| PlatformError::SystemError(format!("EndDeferWindowPos: {err}")))
}
