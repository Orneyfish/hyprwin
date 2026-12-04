//! Watchdog supervisor primitives:
//! - Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`)
//! - `ShellDesktopSwitchEvent` (`OpenEventW` / `SetEvent`)
//! - `CreateFileMappingW` backed by [`SharedCloakLedgerBuffer`]
//! - Kernel `RegisterHotKey` (`CTRL+ALT+Backspace`) emergency recovery chord

use std::fmt;
use std::mem::size_of;
use std::ptr;

use crate::PlatformError;
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, INVALID_HANDLE_VALUE,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_ALL_ACCESS, PAGE_READWRITE};
use windows::Win32::System::Threading::{
    EVENT_MODIFY_STATE, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_BACK,
};
use windows::core::{PCWSTR, w};

use crate::shared_ledger::SharedCloakLedgerBuffer;

use super::{SafeFileMapping, SafeHandle, map_win32_error, to_wide_null};

/// Default Win32 named file mapping object for [`SharedCloakLedgerBuffer`].
pub const DEFAULT_LEDGER_MAPPING_NAME: &str = "Local\\HyprWinCloakLedger";

/// Hotkey identifier registered for the `CTRL+ALT+Backspace` watchdog recovery chord.
pub const EMERGENCY_HOTKEY_ID: i32 = 0x4857;

/// RAII wrapper around a Win32 Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
///
/// Ensures all child daemon/shell processes terminate if the watchdog exits unexpectedly.
#[derive(Debug)]
pub struct KillOnCloseJob {
    handle: SafeHandle,
}

impl KillOnCloseJob {
    /// Creates an unnamed, non-inheritable Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
    ///
    /// # Errors
    /// Returns [`PlatformError::SystemError`] if `CreateJobObjectW` or `SetInformationJobObject` fails.
    pub fn create() -> Result<Self, PlatformError> {
        // SAFETY: Passing `None` for security attributes creates a non-inheritable handle so
        // child processes cannot keep the job alive after the watchdog closes it.
        let handle = SafeHandle::from_result(
            unsafe { CreateJobObjectW(None, PCWSTR::null()) },
            "CreateJobObjectW",
        )?;

        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).unwrap_or(0);

        // SAFETY: `handle.as_raw()` is a valid Job Object handle and `limits` matches
        // `JobObjectExtendedLimitInformation`.
        unsafe {
            SetInformationJobObject(
                handle.as_raw(),
                JobObjectExtendedLimitInformation,
                ptr::from_ref(&limits).cast(),
                size,
            )
        }
        .map_err(|err| map_win32_error("SetInformationJobObject", &err))?;

        Ok(Self { handle })
    }

    /// Assigns `process_handle` to this Job Object so it is bound to the watchdog lifetime.
    ///
    /// # Errors
    /// Returns [`PlatformError::SystemError`] if `AssignProcessToJobObject` fails.
    pub fn assign_process(&self, process_handle: HANDLE) -> Result<(), PlatformError> {
        if process_handle.is_invalid() || process_handle.0.is_null() {
            return Err(PlatformError::SystemError(
                "AssignProcessToJobObject: invalid process handle".to_string(),
            ));
        }
        // SAFETY: `self.handle.as_raw()` is a valid Job Object handle and `process_handle` was
        // verified non-null and not `INVALID_HANDLE_VALUE`.
        unsafe { AssignProcessToJobObject(self.handle.as_raw(), process_handle) }
            .map_err(|err| map_win32_error("AssignProcessToJobObject", &err))
    }

    /// Returns the underlying raw Job Object `HANDLE`.
    pub const fn as_raw(&self) -> HANDLE {
        self.handle.as_raw()
    }
}

/// Signals `Winlogon`'s `ShellDesktopSwitchEvent` via `OpenEventW` + `SetEvent` so Windows
/// transitions out of the logon screen when `HyprWin` replaces `explorer.exe`.
///
/// # Errors
/// Returns [`PlatformError::SystemError`] if `OpenEventW` or `SetEvent` fails.
pub fn signal_shell_desktop_switch_event() -> Result<(), PlatformError> {
    // SAFETY: `w!("ShellDesktopSwitchEvent")` is a static NUL-terminated UTF-16 string literal.
    let event = SafeHandle::from_result(
        unsafe { OpenEventW(EVENT_MODIFY_STATE, false, w!("ShellDesktopSwitchEvent")) },
        "OpenEventW(ShellDesktopSwitchEvent)",
    )?;
    // SAFETY: `event.as_raw()` is a valid event handle opened with `EVENT_MODIFY_STATE`.
    unsafe { SetEvent(event.as_raw()) }
        .map_err(|err| map_win32_error("SetEvent(ShellDesktopSwitchEvent)", &err))
}

/// Checks whether the environment/session indicates `HyprWin` is acting as the active shell.
pub fn is_explorer_shell_replaced() -> bool {
    if std::env::var_os("HYPRWIN_SHELL_REPLACED").is_some() {
        return true;
    }
    // SAFETY: `w!("ShellDesktopSwitchEvent")` is a valid static wide string literal.
    unsafe {
        OpenEventW(
            SYNCHRONIZATION_SYNCHRONIZE,
            false,
            w!("ShellDesktopSwitchEvent"),
        )
    }
    .map(SafeHandle::new)
    .is_ok_and(|opt| opt.is_some())
}

/// Out-of-process shared-memory cloak ledger backed by `CreateFileMappingW` + `MapViewOfFile`
/// and [`SharedCloakLedgerBuffer`].
#[derive(Debug)]
pub struct SharedLedgerMapping {
    mapping: SafeFileMapping,
}

impl SharedLedgerMapping {
    /// Creates or opens a named paging-file mapping sized for [`SharedCloakLedgerBuffer`].
    ///
    /// Newly created mappings (or mappings lacking a valid header) are initialized in place.
    ///
    /// # Errors
    /// Returns [`PlatformError::SystemError`] if `CreateFileMappingW` or `MapViewOfFile` fails.
    pub fn create_or_open(name: &str) -> Result<Self, PlatformError> {
        let mapping_name = if name.is_empty() {
            DEFAULT_LEDGER_MAPPING_NAME
        } else {
            name
        };
        let wide_name = to_wide_null(mapping_name);
        let size_u32 = u32::try_from(SharedCloakLedgerBuffer::BYTE_SIZE).map_err(|_| {
            PlatformError::SystemError("SharedCloakLedgerBuffer exceeds u32 size".to_string())
        })?;

        // SAFETY: `INVALID_HANDLE_VALUE` creates a paging-file-backed section and `wide_name`
        // is NUL-terminated UTF-16. `CreateFileMappingW` returns a `Result<HANDLE>`.
        let handle = SafeHandle::from_result(
            unsafe {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    0,
                    size_u32,
                    PCWSTR(wide_name.as_ptr()),
                )
            },
            "CreateFileMappingW",
        )?;

        // SAFETY: `GetLastError` reads the calling thread's last-error slot immediately after
        // `CreateFileMappingW` to distinguish creation from attaching to an existing section.
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

        let mut mapping = SafeFileMapping::map(
            handle,
            FILE_MAP_ALL_ACCESS,
            SharedCloakLedgerBuffer::BYTE_SIZE,
        )?;

        if !already_exists || !SharedCloakLedgerBuffer::has_valid_buffer_bytes(mapping.as_slice()) {
            let initial = SharedCloakLedgerBuffer::new();
            if !initial.encode_bytes(mapping.as_mut_slice()) {
                return Err(PlatformError::SystemError(
                    "failed to initialize SharedCloakLedgerBuffer".to_string(),
                ));
            }
        }

        Ok(Self { mapping })
    }

    /// Records `(hwnd, pid)` into the shared-memory [`SharedCloakLedgerBuffer`].
    ///
    /// # Errors
    /// Returns [`PlatformError::SystemError`] if the header is invalid or all 512 slots are full.
    pub fn record(&mut self, hwnd: u64, pid: u32) -> Result<(), PlatformError> {
        let mut buf = self.read_buffer()?;
        buf.record(hwnd, pid)
            .map_err(|err| PlatformError::SystemError(err.to_string()))?;
        self.write_buffer(&buf)
    }

    /// Removes `hwnd` from the shared-memory [`SharedCloakLedgerBuffer`].
    ///
    /// # Errors
    /// Returns [`PlatformError::SystemError`] if the mapped buffer is corrupt.
    pub fn remove(&mut self, hwnd: u64) -> Result<bool, PlatformError> {
        let mut buf = self.read_buffer()?;
        let removed = buf.remove(hwnd);
        if removed {
            self.write_buffer(&buf)?;
        }
        Ok(removed)
    }

    /// Drains all active `(hwnd, pid)` entries from the shared-memory buffer for recovery.
    ///
    /// # Errors
    /// Returns [`PlatformError::SystemError`] if the mapped buffer is corrupt.
    pub fn drain_active(&mut self, out: &mut Vec<(u64, u32)>) -> Result<(), PlatformError> {
        let mut buf = self.read_buffer()?;
        buf.drain_active(out);
        self.write_buffer(&buf)
    }

    /// Returns the number of active entries currently stored in the shared-memory buffer.
    pub fn active_count(&self) -> usize {
        SharedCloakLedgerBuffer::decode_bytes(self.mapping.as_slice())
            .map_or(0, |buf| buf.active_count())
    }

    fn read_buffer(&self) -> Result<SharedCloakLedgerBuffer, PlatformError> {
        SharedCloakLedgerBuffer::decode_bytes(self.mapping.as_slice()).ok_or_else(|| {
            PlatformError::SystemError("corrupt SharedCloakLedgerBuffer header".to_string())
        })
    }

    fn write_buffer(&mut self, buf: &SharedCloakLedgerBuffer) -> Result<(), PlatformError> {
        if buf.encode_bytes(self.mapping.as_mut_slice()) {
            Ok(())
        } else {
            Err(PlatformError::SystemError(
                "failed to write SharedCloakLedgerBuffer".to_string(),
            ))
        }
    }
}

/// RAII guard for the kernel-registered `CTRL+ALT+Backspace` watchdog recovery hotkey.
pub struct EmergencyHotkey {
    hwnd: Option<HWND>,
    id: i32,
}

impl fmt::Debug for EmergencyHotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmergencyHotkey")
            .field("hwnd", &self.hwnd.map(|h| h.0))
            .field("id", &self.id)
            .finish()
    }
}

impl Drop for EmergencyHotkey {
    fn drop(&mut self) {
        // SAFETY: `self.id` was registered on `self.hwnd` (or the current thread when `None`)
        // and has not yet been unregistered.
        let _ = unsafe { UnregisterHotKey(self.hwnd.as_ref(), self.id) };
    }
}

/// Registers the kernel `CTRL+ALT+Backspace` (`MOD_CONTROL | MOD_ALT | MOD_NOREPEAT`, `VK_BACK`)
/// emergency watchdog recovery chord via `RegisterHotKey`.
///
/// # Errors
/// Returns [`PlatformError::SystemError`] if `RegisterHotKey` fails (e.g. already claimed).
pub fn register_emergency_hotkey(hwnd: Option<HWND>) -> Result<EmergencyHotkey, PlatformError> {
    let modifiers = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
    // SAFETY: Registers `EMERGENCY_HOTKEY_ID` on the caller-provided window or thread message
    // queue; the returned `EmergencyHotkey` unregisters it on drop.
    unsafe {
        RegisterHotKey(
            hwnd.as_ref(),
            EMERGENCY_HOTKEY_ID,
            modifiers,
            u32::from(VK_BACK.0),
        )
    }
    .map_err(|err| map_win32_error("RegisterHotKey(CTRL+ALT+Backspace)", &err))?;

    Ok(EmergencyHotkey {
        hwnd,
        id: EMERGENCY_HOTKEY_ID,
    })
}
