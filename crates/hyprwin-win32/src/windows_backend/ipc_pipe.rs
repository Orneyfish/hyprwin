//! Authenticated Named Pipe IPC server and client helpers.
//!
//! Enforces `PIPE_REJECT_REMOTE_CLIENTS`, user-owner + Medium-IL SDDL DACL
//! (`D:(A;;GA;;;OW)S:(ML;;NW;;;ME)`), and [`MAX_IPC_FRAME_BYTES`] frame bounds.

use std::fmt;
use std::mem::size_of;

use hyprwin_core::MAX_IPC_FRAME_BYTES;
use windows::Win32::Foundation::{
    ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE, HLOCAL, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, FlushFileBuffers, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, PIPE_ACCESS_OUTBOUND, ReadFile, WriteFile,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::core::{Error as WinError, HRESULT, PCWSTR};

use crate::PlatformError;

use super::{SafeHandle, map_win32_error, to_wide_null};

/// SDDL granting full access to the creator/owner SID (`OW`) and blocking Low-IL /
/// `AppContainer` writes via a Medium-IL mandatory integrity label (`S:(ML;;NW;;;ME)`).
pub const PIPE_SDDL: &str = "D:(A;;GA;;;OW)S:(ML;;NW;;;ME)";

/// RAII wrapper around a Win32 security descriptor allocated by
/// `ConvertStringSecurityDescriptorToSecurityDescriptorW` and freed via `LocalFree`.
struct SafeSecurityDescriptor(PSECURITY_DESCRIPTOR);

impl SafeSecurityDescriptor {
    fn from_sddl(sddl: &str) -> Result<Self, PlatformError> {
        let wide_sddl = to_wide_null(sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `wide_sddl` is NUL-terminated UTF-16 and `sd` is an out-pointer populated by
        // `ConvertStringSecurityDescriptorToSecurityDescriptorW` on success.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(wide_sddl.as_ptr()),
                SDDL_REVISION_1,
                &raw mut sd,
                None,
            )
        }
        .map_err(|err| {
            map_win32_error("ConvertStringSecurityDescriptorToSecurityDescriptorW", &err)
        })?;

        if sd.0.is_null() {
            return Err(PlatformError::SystemError(
                "SDDL conversion yielded null PSECURITY_DESCRIPTOR".to_string(),
            ));
        }
        Ok(Self(sd))
    }

    const fn as_raw(&self) -> PSECURITY_DESCRIPTOR {
        self.0
    }
}

impl fmt::Debug for SafeSecurityDescriptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SafeSecurityDescriptor")
            .field(&self.0.0)
            .finish()
    }
}

impl Drop for SafeSecurityDescriptor {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: `self.0.0` was allocated by `ConvertStringSecurityDescriptorToSecurityDescriptorW`
            // and is freed exactly once via `LocalFree`.
            let _ = unsafe { LocalFree(HLOCAL(self.0.0)) };
        }
    }
}

/// Creates a Named Pipe server instance enforcing `PIPE_REJECT_REMOTE_CLIENTS` and [`PIPE_SDDL`].
///
/// # Errors
/// Returns [`PlatformError::SystemError`] if SDDL conversion or `CreateNamedPipeW` fails.
pub fn create_secure_pipe_server(
    pipe_name: &str,
    max_instances: u32,
    outbound_only: bool,
) -> Result<SafeHandle, PlatformError> {
    let sd = SafeSecurityDescriptor::from_sddl(PIPE_SDDL)?;
    let sa = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
        lpSecurityDescriptor: sd.as_raw().0,
        bInheritHandle: false.into(),
    };

    let wide_name = to_wide_null(pipe_name);
    let open_mode = if outbound_only {
        PIPE_ACCESS_OUTBOUND
    } else {
        PIPE_ACCESS_DUPLEX
    };
    let pipe_mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    let buf_bytes = u32::try_from(MAX_IPC_FRAME_BYTES).unwrap_or(65_536);

    // SAFETY: `wide_name` is NUL-terminated UTF-16 and `sa` remains valid for the synchronous
    // `CreateNamedPipeW` call; `sd` outlives `sa` until after `CreateNamedPipeW` returns.
    let raw = unsafe {
        CreateNamedPipeW(
            PCWSTR(wide_name.as_ptr()),
            open_mode,
            pipe_mode,
            max_instances,
            buf_bytes,
            buf_bytes,
            0,
            Some(&raw const sa),
        )
    };
    SafeHandle::new(raw).ok_or_else(|| {
        PlatformError::SystemError(format!(
            "CreateNamedPipeW({pipe_name}): {}",
            WinError::from_win32()
        ))
    })
}

/// Blocks until a client connects to the Named Pipe server instance.
///
/// Treats `ERROR_PIPE_CONNECTED` (client connected before `ConnectNamedPipe`) as success.
///
/// # Errors
/// Returns [`PlatformError::SystemError`] if `ConnectNamedPipe` fails with another error.
pub fn accept_pipe_client(pipe: &SafeHandle) -> Result<(), PlatformError> {
    // SAFETY: `pipe.as_raw()` is a valid server Named Pipe handle owned by `pipe`.
    match unsafe { ConnectNamedPipe(pipe.as_raw(), None) } {
        Ok(()) => Ok(()),
        Err(err) if err.code() == HRESULT::from_win32(ERROR_PIPE_CONNECTED.0) => Ok(()),
        Err(err) => Err(map_win32_error("ConnectNamedPipe", &err)),
    }
}

/// Disconnects the current Named Pipe client so the server handle can be reused.
///
/// # Errors
/// Returns [`PlatformError::SystemError`] if `DisconnectNamedPipe` fails.
pub fn disconnect_pipe_client(pipe: &SafeHandle) -> Result<(), PlatformError> {
    // SAFETY: `pipe.as_raw()` is a valid server Named Pipe handle owned by `pipe`.
    unsafe { DisconnectNamedPipe(pipe.as_raw()) }
        .map_err(|err| map_win32_error("DisconnectNamedPipe", &err))
}

/// Opens a client connection to an existing local Named Pipe.
///
/// # Errors
/// Returns [`PlatformError::SystemError`] if `CreateFileW` fails.
pub fn connect_pipe_client(pipe_name: &str) -> Result<SafeHandle, PlatformError> {
    let wide_name = to_wide_null(pipe_name);
    let access = GENERIC_READ.0 | GENERIC_WRITE.0;
    // SAFETY: `wide_name` is NUL-terminated UTF-16 and `CreateFileW` returns a `Result<HANDLE>`.
    SafeHandle::from_result(
        unsafe {
            CreateFileW(
                PCWSTR(wide_name.as_ptr()),
                access,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None::<&HANDLE>,
            )
        },
        "CreateFileW(pipe)",
    )
}

/// Writes a length-prefixed (`u32` little-endian) IPC frame, enforcing [`MAX_IPC_FRAME_BYTES`].
///
/// # Errors
/// Returns [`PlatformError::SystemError`] if `payload.len() > MAX_IPC_FRAME_BYTES` or I/O fails.
pub fn write_framed_message(pipe: &SafeHandle, payload: &[u8]) -> Result<(), PlatformError> {
    if payload.is_empty() || payload.len() > MAX_IPC_FRAME_BYTES {
        return Err(PlatformError::SystemError(format!(
            "IPC frame size {} out of bounds (1..={MAX_IPC_FRAME_BYTES})",
            payload.len()
        )));
    }
    let len_u32 = u32::try_from(payload.len())
        .map_err(|_| PlatformError::SystemError("IPC frame length overflows u32".to_string()))?;
    write_all(pipe, &len_u32.to_le_bytes())?;
    write_all(pipe, payload)?;
    // SAFETY: `pipe.as_raw()` is a valid Named Pipe handle.
    unsafe { FlushFileBuffers(pipe.as_raw()) }
        .map_err(|err| map_win32_error("FlushFileBuffers", &err))
}

/// Reads a length-prefixed (`u32` little-endian) IPC frame, enforcing [`MAX_IPC_FRAME_BYTES`]
/// before allocating the payload buffer.
///
/// # Errors
/// Returns [`PlatformError::SystemError`] on invalid frame length or read failure.
pub fn read_framed_message(pipe: &SafeHandle) -> Result<Vec<u8>, PlatformError> {
    let mut header = [0u8; 4];
    read_exact(pipe, &mut header)?;
    let frame_len = u32::from_le_bytes(header) as usize;
    if frame_len == 0 || frame_len > MAX_IPC_FRAME_BYTES {
        return Err(PlatformError::SystemError(format!(
            "rejected oversized/empty IPC frame length {frame_len} (max {MAX_IPC_FRAME_BYTES})"
        )));
    }
    let mut payload = vec![0u8; frame_len];
    read_exact(pipe, &mut payload)?;
    Ok(payload)
}

fn write_all(pipe: &SafeHandle, mut buf: &[u8]) -> Result<(), PlatformError> {
    while !buf.is_empty() {
        let mut written: u32 = 0;
        // SAFETY: `pipe.as_raw()` is valid and `buf` / `written` remain live for `WriteFile`.
        unsafe { WriteFile(pipe.as_raw(), Some(buf), Some(&raw mut written), None) }
            .map_err(|err| map_win32_error("WriteFile(pipe)", &err))?;
        if written == 0 {
            return Err(PlatformError::SystemError(
                "WriteFile(pipe) wrote 0 bytes".to_string(),
            ));
        }
        buf = &buf[written as usize..];
    }
    Ok(())
}

fn read_exact(pipe: &SafeHandle, mut buf: &mut [u8]) -> Result<(), PlatformError> {
    while !buf.is_empty() {
        let mut read_bytes: u32 = 0;
        // SAFETY: `pipe.as_raw()` is valid and `buf` / `read_bytes` remain live for `ReadFile`.
        unsafe { ReadFile(pipe.as_raw(), Some(buf), Some(&raw mut read_bytes), None) }
            .map_err(|err| map_win32_error("ReadFile(pipe)", &err))?;
        if read_bytes == 0 {
            return Err(PlatformError::SystemError(
                "ReadFile(pipe) encountered unexpected EOF".to_string(),
            ));
        }
        buf = &mut buf[read_bytes as usize..];
    }
    Ok(())
}
