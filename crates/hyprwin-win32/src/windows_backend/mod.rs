//! Native Windows `Win32`/`DWM`/Shell backend.
//!
//! All raw `HANDLE`/`HWND`/`HHOOK`/`HWINEVENTHOOK` resources introduced here are wrapped
//! in RAII `Drop` guards with explicit `// SAFETY:` invariants.

#![allow(unsafe_code)]

pub mod dwm;
pub mod hooks;
pub mod ipc_pipe;
pub mod monitors;
pub mod watchdog;

use std::ffi::c_void;
use std::fmt;
use std::slice;

use hyprwin_core::{ConnectedMonitor, MonitorId, PhysicalRect, WindowId};

use crate::{CloakLedger, PlatformBackend, PlatformError, PlatformEvent};
use windows::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, ERROR_ACCESS_DENIED, ERROR_INVALID_WINDOW_HANDLE, HANDLE, HWND,
};
use windows::Win32::System::Memory::{
    FILE_MAP, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, UnmapViewOfFile,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{HHOOK, UnhookWindowsHookEx};
use windows::core::{Error as WinError, HRESULT};

/// RAII wrapper around a Win32 `HANDLE` ensuring `CloseHandle` runs on drop.
pub struct SafeHandle(HANDLE);

impl SafeHandle {
    /// Wraps `raw` if it is non-null and not `INVALID_HANDLE_VALUE`.
    pub fn new(raw: HANDLE) -> Option<Self> {
        if raw.is_invalid() || raw.0.is_null() {
            None
        } else {
            Some(Self(raw))
        }
    }

    /// Converts a `windows::core::Result<HANDLE>` into a validated [`SafeHandle`].
    ///
    /// # Errors
    /// Returns [`PlatformError::SystemError`] if `res` is an error or yields an invalid handle.
    pub fn from_result(
        res: windows::core::Result<HANDLE>,
        context: &str,
    ) -> Result<Self, PlatformError> {
        let raw = res.map_err(|err| map_win32_error(context, &err))?;
        Self::new(raw).ok_or_else(|| {
            PlatformError::SystemError(format!("{context}: received invalid Win32 HANDLE"))
        })
    }

    /// Returns the underlying raw `HANDLE` without transferring ownership.
    pub const fn as_raw(&self) -> HANDLE {
        self.0
    }
}

impl fmt::Debug for SafeHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SafeHandle").field(&self.0.0).finish()
    }
}

impl Drop for SafeHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` is a valid, uniquely owned Win32 `HANDLE` acquired by this guard
            // and is closed exactly once here upon drop.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// RAII wrapper around a Win32 `HHOOK` ensuring `UnhookWindowsHookEx` runs on drop.
pub struct SafeHook(HHOOK);

impl SafeHook {
    /// Wraps `raw` if it is non-null and valid.
    pub fn new(raw: HHOOK) -> Option<Self> {
        if raw.is_invalid() || raw.0.is_null() {
            None
        } else {
            Some(Self(raw))
        }
    }

    /// Returns the underlying raw `HHOOK`.
    pub const fn as_raw(&self) -> HHOOK {
        self.0
    }
}

impl fmt::Debug for SafeHook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SafeHook").field(&self.0.0).finish()
    }
}

impl Drop for SafeHook {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` was returned by `SetWindowsHookExW` on this thread and has not
            // yet been unhooked.
            let _ = unsafe { UnhookWindowsHookEx(self.0) };
        }
    }
}

/// RAII wrapper around a Win32 `HWINEVENTHOOK` ensuring `UnhookWinEvent` runs on drop.
pub struct SafeWinEventHook(HWINEVENTHOOK);

impl SafeWinEventHook {
    /// Wraps `raw` if it is non-null and valid.
    pub fn new(raw: HWINEVENTHOOK) -> Option<Self> {
        if raw.is_invalid() || raw.0.is_null() {
            None
        } else {
            Some(Self(raw))
        }
    }

    /// Returns the underlying raw `HWINEVENTHOOK`.
    pub const fn as_raw(&self) -> HWINEVENTHOOK {
        self.0
    }
}

impl fmt::Debug for SafeWinEventHook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SafeWinEventHook").field(&self.0.0).finish()
    }
}

impl Drop for SafeWinEventHook {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` was created by `SetWinEventHook` and is unhooked exactly once
            // when this guard drops.
            let _ = unsafe { UnhookWinEvent(self.0) };
        }
    }
}

/// RAII wrapper owning a `CreateFileMappingW` handle and its `MapViewOfFile` view.
///
/// Field order ensures `UnmapViewOfFile` runs in `Drop` before `SafeHandle` closes the mapping.
pub struct SafeFileMapping {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    size: usize,
    _handle: SafeHandle,
}

impl SafeFileMapping {
    /// Maps `size` bytes of `handle` with `access` into the current process address space.
    ///
    /// # Errors
    /// Returns [`PlatformError::SystemError`] if `size == 0` or `MapViewOfFile` returns null.
    pub fn map(handle: SafeHandle, access: FILE_MAP, size: usize) -> Result<Self, PlatformError> {
        if size == 0 {
            return Err(PlatformError::SystemError(
                "cannot map zero-sized file mapping view".to_string(),
            ));
        }
        // SAFETY: `handle.as_raw()` is a valid section handle owned by `handle`, and `size`
        // bytes are requested starting at offset 0. Null return is checked immediately below.
        let view = unsafe { MapViewOfFile(handle.as_raw(), access, 0, 0, size) };
        if view.Value.is_null() {
            return Err(PlatformError::SystemError(format!(
                "MapViewOfFile failed: {}",
                WinError::from_win32()
            )));
        }
        Ok(Self {
            view,
            size,
            _handle: handle,
        })
    }

    /// Returns an immutable byte slice over the mapped view.
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: `self.view.Value` is non-null and backed by at least `self.size` valid mapped
        // bytes for the lifetime of `self`.
        unsafe { slice::from_raw_parts(self.view.Value.cast::<u8>(), self.size) }
    }

    /// Returns a mutable byte slice over the mapped view.
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: `self.view.Value` is non-null, writable (caller mapped with write access), and
        // exclusively borrowed via `&mut self` for `self.size` bytes.
        unsafe { slice::from_raw_parts_mut(self.view.Value.cast::<u8>(), self.size) }
    }
}

impl fmt::Debug for SafeFileMapping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SafeFileMapping")
            .field("view", &self.view.Value)
            .field("size", &self.size)
            .field("handle", &self._handle)
            .finish()
    }
}

impl Drop for SafeFileMapping {
    fn drop(&mut self) {
        if !self.view.Value.is_null() {
            // SAFETY: `self.view` was returned by `MapViewOfFile` and has not yet been unmapped;
            // `_handle` stays alive until after this `Drop` body completes.
            let _ = unsafe { UnmapViewOfFile(self.view) };
        }
    }
}

/// Native Windows `Win32`/`DWM`/Shell implementation of [`PlatformBackend`].
#[derive(Debug, Default)]
pub struct WindowsBackend {
    shared_ledger: Option<watchdog::SharedLedgerMapping>,
    fallback_ledger: CloakLedger,
    event_pump: Option<hooks::EventPump>,
    explorer_replaced: bool,
}

impl WindowsBackend {
    /// Creates a [`WindowsBackend`] backed by the shared-memory [`SharedCloakLedgerBuffer`](crate::SharedCloakLedgerBuffer)
    /// and an active event pump (`WH_KEYBOARD_LL` + `SetWinEventHook`).
    ///
    /// # Errors
    /// Returns [`PlatformError`] if shared memory mapping or hook initialization fails.
    pub fn new(ledger_name: &str) -> Result<Self, PlatformError> {
        let shared_ledger = watchdog::SharedLedgerMapping::create_or_open(ledger_name)?;
        let event_pump = hooks::EventPump::start()?;
        Ok(Self {
            shared_ledger: Some(shared_ledger),
            fallback_ledger: CloakLedger::new(),
            event_pump: Some(event_pump),
            explorer_replaced: watchdog::is_explorer_shell_replaced(),
        })
    }
}

impl PlatformBackend for WindowsBackend {
    fn enumerate_monitors(&self) -> Result<Vec<ConnectedMonitor>, PlatformError> {
        monitors::enumerate_monitors()
    }

    fn poll_events(&mut self, out: &mut Vec<PlatformEvent>) -> Result<(), PlatformError> {
        out.clear();
        if let Some(pump) = &mut self.event_pump {
            pump.poll_events(out);
        }
        Ok(())
    }

    fn apply_window_rects(
        &mut self,
        placements: &[(WindowId, PhysicalRect)],
    ) -> Result<(), PlatformError> {
        dwm::apply_window_rects(placements)
    }

    fn set_window_cloaked(
        &mut self,
        id: WindowId,
        pid: u32,
        cloaked: bool,
    ) -> Result<(), PlatformError> {
        if cloaked {
            if let Some(ledger) = &mut self.shared_ledger {
                ledger.record(id.0, pid)?;
            } else {
                self.fallback_ledger.record(id, pid);
            }
            if let Err(err) = dwm::set_window_cloaked(id, true) {
                if let Some(ledger) = &mut self.shared_ledger {
                    let _ = ledger.remove(id.0);
                } else {
                    self.fallback_ledger.remove(id);
                }
                return Err(err);
            }
            Ok(())
        } else {
            dwm::set_window_cloaked(id, false)?;
            if let Some(ledger) = &mut self.shared_ledger {
                let _ = ledger.remove(id.0);
            } else {
                self.fallback_ledger.remove(id);
            }
            Ok(())
        }
    }

    fn uncloak_all(&mut self) -> Result<usize, PlatformError> {
        let mut entries = Vec::new();
        if let Some(ledger) = &mut self.shared_ledger {
            ledger.drain_active(&mut entries)?;
        } else {
            for (win_id, pid) in self.fallback_ledger.drain_all() {
                entries.push((win_id.0, pid));
            }
        }
        let mut restored = 0usize;
        for (hwnd_raw, _pid) in entries {
            if dwm::set_window_cloaked(WindowId(hwnd_raw), false).is_ok() {
                restored += 1;
            }
        }
        Ok(restored)
    }

    fn set_work_area(
        &mut self,
        monitor: MonitorId,
        area: PhysicalRect,
    ) -> Result<(), PlatformError> {
        monitors::set_work_area(monitor, area)
    }

    fn is_explorer_shell_replaced(&self) -> bool {
        self.explorer_replaced
    }
}

pub(crate) fn to_wide_null(input: &str) -> Vec<u16> {
    input.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn from_wide_null(wide: &[u16]) -> String {
    let end = wide.iter().position(|&ch| ch == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

pub(crate) fn hwnd_from_id(id: WindowId) -> Result<HWND, PlatformError> {
    if id.0 == 0 {
        return Err(PlatformError::WindowNotFound(id));
    }
    let ptr_val = usize::try_from(id.0).map_err(|_| PlatformError::WindowNotFound(id))?;
    Ok(HWND(ptr_val as *mut c_void))
}

pub(crate) fn id_from_hwnd(hwnd: HWND) -> WindowId {
    WindowId(hwnd.0 as usize as u64)
}

pub(crate) fn map_win32_window_error(id: WindowId, err: &WinError) -> PlatformError {
    let code = err.code();
    if code == E_ACCESSDENIED || code == HRESULT::from_win32(ERROR_ACCESS_DENIED.0) {
        PlatformError::AccessDenied(id)
    } else if code == HRESULT::from_win32(ERROR_INVALID_WINDOW_HANDLE.0) {
        PlatformError::WindowNotFound(id)
    } else {
        PlatformError::SystemError(format!("window {}: {err}", id.0))
    }
}

pub(crate) fn map_win32_error(context: &str, err: &WinError) -> PlatformError {
    PlatformError::SystemError(format!("{context}: {err}"))
}
