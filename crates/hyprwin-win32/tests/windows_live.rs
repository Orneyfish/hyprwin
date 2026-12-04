#![cfg(target_os = "windows")]
#![allow(unsafe_code)]

use std::mem::size_of;
use std::thread;

use hyprwin_core::{PhysicalRect, WindowId};
use hyprwin_win32::windows_backend::{dwm, ipc_pipe, monitors, watchdog};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetWindowRect, IDC_ARROW, LoadCursorW, MSG, PM_REMOVE, PeekMessageW, RegisterClassExW,
    TranslateMessage, WINDOW_EX_STYLE, WNDCLASSEXW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};
use windows::core::w;

struct WindowGuard(HWND);

impl Drop for WindowGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: `self.0` was created on this thread and is destroyed once on guard drop.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }
}

unsafe extern "system" fn test_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Standard Win32 default message processing for synthetic test window.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn pump_messages(hwnd: HWND) {
    let mut msg = MSG::default();
    for _ in 0..32 {
        // SAFETY: `msg` is valid stack storage and `hwnd` is owned by this thread.
        let has_msg = unsafe { PeekMessageW(&raw mut msg, hwnd, 0, 0, PM_REMOVE) };
        if !has_msg.as_bool() {
            break;
        }
        // SAFETY: Dispatches queued Win32 messages for our synthetic test window.
        unsafe {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
}

#[test]
fn windows_live_monitor_enumeration() -> Result<(), String> {
    let list = monitors::enumerate_monitors().map_err(|e| e.to_string())?;
    if list.is_empty() {
        return Err("expected at least one connected Windows display".to_string());
    }
    let primary = &list[0];
    if primary.width == 0 || primary.height == 0 {
        return Err(format!(
            "monitor `{}` has degenerate bounds {}x{}",
            primary.name, primary.width, primary.height
        ));
    }
    println!(
        "enumerated {} Windows monitor(s); primary=`{}` ({}x{}, scale={})",
        list.len(),
        primary.name,
        primary.width,
        primary.height,
        primary.dpi_scale
    );
    Ok(())
}

#[test]
fn windows_live_dwm_window_lifecycle() -> Result<(), String> {
    let class_name = w!("HyprWinDwmTestWindow");
    // SAFETY: Standard Win32 predefined arrow cursor lookup.
    let cursor =
        unsafe { LoadCursorW(None, IDC_ARROW) }.map_err(|e| format!("LoadCursorW failed: {e}"))?;

    #[allow(clippy::cast_possible_truncation)]
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(test_wnd_proc),
        hInstance: HINSTANCE::default(),
        hCursor: cursor,
        lpszClassName: class_name,
        ..WNDCLASSEXW::default()
    };

    // SAFETY: Stack-allocated `WNDCLASSEXW` with valid `cbSize`.
    let atom = unsafe { RegisterClassExW(&raw const wc) };
    if atom == 0 {
        return Err("RegisterClassExW failed".to_string());
    }

    // SAFETY: Creates a visible top-level Win32 window for DWM attribute & placement tests.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("HyprWin DWM Live Test"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            60,
            60,
            420,
            320,
            None,
            None,
            None,
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

    let guard = WindowGuard(hwnd);
    pump_messages(guard.0);
    let win_id = WindowId(guard.0.0 as usize as u64);

    let insets = dwm::compute_frame_insets(win_id)
        .map_err(|e| format!("compute_frame_insets failed: {e}"))?;
    let ext =
        dwm::extended_frame_rect(win_id).map_err(|e| format!("extended_frame_rect failed: {e}"))?;
    println!(
        "compute_frame_insets={insets:?}, extended={}x{}",
        ext.width, ext.height
    );
    if ext.width == 0 || ext.height == 0 {
        return Err(format!(
            "extended_frame_rect returned empty dims {}x{}",
            ext.width, ext.height
        ));
    }

    if dwm::is_hung_window(win_id).map_err(|e| format!("is_hung_window failed: {e}"))? {
        return Err("fresh test window unexpectedly reported as hung".to_string());
    }
    if dwm::is_cloaked_by_shell(win_id).map_err(|e| format!("is_cloaked_by_shell failed: {e}"))? {
        return Err("top-level test window unexpectedly marked DWM_CLOAKED_SHELL".to_string());
    }

    match dwm::set_window_rounded_corners(win_id) {
        Ok(()) => println!("set_window_rounded_corners: ok"),
        Err(e) if e.to_string().contains("0x80070057") => {
            println!("set_window_rounded_corners: skipped (E_INVALIDARG on Server/basic DWM: {e})");
        }
        Err(e) => return Err(format!("set_window_rounded_corners failed: {e}")),
    }
    match dwm::set_window_border_color(win_id, dwm::rgb_to_colorref(0xb4, 0xbe, 0xfe)) {
        Ok(()) => println!("set_window_border_color: ok"),
        Err(e) if e.to_string().contains("0x80070057") => {
            println!("set_window_border_color: skipped (E_INVALIDARG on Server/basic DWM: {e})");
        }
        Err(e) => return Err(format!("set_window_border_color failed: {e}")),
    }

    let target = PhysicalRect::new(110, 90, 500, 360);
    dwm::apply_window_rects(&[(win_id, target)])
        .map_err(|e| format!("apply_window_rects failed: {e}"))?;
    pump_messages(guard.0);

    let mut actual = RECT::default();
    // SAFETY: `actual` is a valid stack `RECT` for `GetWindowRect`.
    unsafe { GetWindowRect(guard.0, &raw mut actual) }
        .map_err(|e| format!("GetWindowRect failed: {e}"))?;
    let actual_w = actual.right - actual.left;
    let actual_h = actual.bottom - actual.top;
    if actual.left != target.x || actual.top != target.y || actual_w != 500 || actual_h != 360 {
        return Err(format!(
            "apply_window_rects mismatch: got ({}, {}, {}x{}), expected (110, 90, 500x360)",
            actual.left, actual.top, actual_w, actual_h
        ));
    }
    println!(
        "apply_window_rects: verified ({}, {}, {}x{})",
        actual.left, actual.top, actual_w, actual_h
    );

    dwm::set_window_cloaked(win_id, true)
        .map_err(|e| format!("set_window_cloaked(true) failed: {e}"))?;
    dwm::set_window_cloaked(win_id, false)
        .map_err(|e| format!("set_window_cloaked(false) failed: {e}"))?;
    println!("set_window_cloaked(true/false): ok");

    println!(
        "DWM lifecycle OK (insets={:?}, extended={}x{})",
        insets, ext.width, ext.height
    );
    Ok(())
}

#[test]
fn windows_live_named_pipe_ipc_roundtrip() -> Result<(), String> {
    let pipe_name = format!(r"\\.\pipe\hyprwin-live-test-{}", std::process::id());
    let server =
        ipc_pipe::create_secure_pipe_server(&pipe_name, 1, false).map_err(|e| e.to_string())?;
    let client_pipe = pipe_name;

    let handle = thread::spawn(move || -> Result<Vec<u8>, String> {
        let client = ipc_pipe::connect_pipe_client(&client_pipe).map_err(|e| e.to_string())?;
        ipc_pipe::write_framed_message(&client, b"ping-hyprwin").map_err(|e| e.to_string())?;
        ipc_pipe::read_framed_message(&client).map_err(|e| e.to_string())
    });

    ipc_pipe::accept_pipe_client(&server).map_err(|e| e.to_string())?;
    let server_seen = ipc_pipe::read_framed_message(&server).map_err(|e| e.to_string())?;
    ipc_pipe::write_framed_message(&server, b"pong-hyprwin").map_err(|e| e.to_string())?;

    let reply = handle
        .join()
        .map_err(|_| "named pipe client thread panicked".to_string())??;

    if server_seen != b"ping-hyprwin" || reply != b"pong-hyprwin" {
        return Err(format!(
            "unexpected pipe payloads: server={server_seen:?}, client={reply:?}"
        ));
    }
    Ok(())
}

#[test]
fn windows_live_shared_ledger_and_job_object() -> Result<(), String> {
    let name = format!(r"Local\HyprWinLiveTestLedger-{}", std::process::id());
    let mut ledger =
        watchdog::SharedLedgerMapping::create_or_open(&name).map_err(|e| e.to_string())?;
    ledger.record(0x1234, 4242).map_err(|e| e.to_string())?;
    ledger.record(0x5678, 4242).map_err(|e| e.to_string())?;
    if ledger.active_count() != 2 {
        return Err(format!(
            "expected 2 ledger slots, got {}",
            ledger.active_count()
        ));
    }
    let mut drained = Vec::new();
    ledger
        .drain_active(&mut drained)
        .map_err(|e| e.to_string())?;
    if drained.len() != 2 || ledger.active_count() != 0 {
        return Err("failed to drain SharedLedgerMapping cleanly".to_string());
    }

    let job = watchdog::KillOnCloseJob::create().map_err(|e| e.to_string())?;
    if job.as_raw().is_invalid() || job.as_raw().0.is_null() {
        return Err("KillOnCloseJob handle is invalid".to_string());
    }
    Ok(())
}
