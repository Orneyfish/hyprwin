//! Interactive Win32 desktop host window for `hyprwin-shell` (`--desktop`).

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::mem::size_of;

use hyprwin_core::{DrawerTarget, ShellConfig};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, InvalidateRect,
    PAINTSTRUCT, RGBQUAD, SRCCOPY, StretchDIBits, UpdateWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, IDC_ARROW,
    KillTimer, LoadCursorW, MSG, PostQuitMessage, RegisterClassExW, SW_SHOW, SetTimer,
    SetWindowLongPtrW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_CHAR, WM_DESTROY,
    WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_SIZE,
    WM_TIMER, WNDCLASSEXW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};
use windows::core::w;

use crate::layout::build_scene_with_model;
use crate::paint::PaintList;
use crate::raster::{FontSet, rasterize_paint_list};
use crate::state::{ComponentId, DashboardTab, ShellModel};
use crate::theme::CaelestiaScheme;

const TIMER_TICK_ID: usize = 1;
const TIMER_AUTOCLOSE_ID: usize = 2;

/// Configuration options for launching the interactive Win32 desktop shell window.
#[derive(Debug)]
pub struct WindowOpts {
    pub width: u32,
    pub height: u32,
    pub scheme: CaelestiaScheme,
    pub shell_cfg: ShellConfig,
    pub model: ShellModel,
    pub font_ui: Option<Vec<u8>>,
    pub font_bold: Option<Vec<u8>>,
    pub font_mono: Option<Vec<u8>>,
    pub auto_close_ms: Option<u32>,
}

struct WindowState {
    width: u32,
    height: u32,
    scheme: CaelestiaScheme,
    shell_cfg: ShellConfig,
    model: ShellModel,
    font_ui: Option<Vec<u8>>,
    font_bold: Option<Vec<u8>>,
    font_mono: Option<Vec<u8>>,
    last_list: PaintList,
    bgra_buf: Vec<u8>,
    dragging_slider: bool,
    tick_count: u64,
}

impl WindowState {
    fn rerender(&mut self, hwnd: HWND) {
        let list = build_scene_with_model(
            self.width,
            self.height,
            &self.scheme,
            &self.shell_cfg,
            &self.model,
        );
        let fonts = FontSet {
            ui_regular: self.font_ui.as_deref(),
            ui_bold: self.font_bold.as_deref(),
            mono: self.font_mono.as_deref(),
        };
        let Ok(pixmap) = rasterize_paint_list(&list, fonts) else {
            return;
        };
        let rgba = pixmap.data();
        self.bgra_buf.resize(rgba.len(), 0);
        let (dst_chunks, _) = self.bgra_buf.as_chunks_mut::<4>();
        let (src_chunks, _) = rgba.as_chunks::<4>();
        for (dst, src) in dst_chunks.iter_mut().zip(src_chunks.iter()) {
            *dst = [src[2], src[1], src[0], src[3]];
        }
        self.last_list = list;
        // SAFETY: `hwnd` is a valid top-level window owned by the current thread.
        let _ = unsafe { InvalidateRect(hwnd, None, false) };
    }

    #[allow(clippy::cast_possible_truncation)]
    fn advance_tick(&mut self) {
        self.tick_count = self.tick_count.wrapping_add(1);
        let phase = (self.tick_count % 11) as u8;
        self.model.telemetry.cpu_pct = 12 + phase;
        self.model.telemetry.gpu_pct = 8 + (phase % 9);

        if !self.model.telemetry.net_down_history.is_empty() {
            self.model.telemetry.net_down_history.rotate_left(1);
            if let Some(last) = self.model.telemetry.net_down_history.last_mut() {
                let step = (self.tick_count % 7) as u8;
                let jitter = (f32::from(step) - 3.0) * 0.04;
                *last = (*last + jitter).clamp(0.18, 0.94);
            }
        }
        if !self.model.telemetry.net_up_history.is_empty() {
            self.model.telemetry.net_up_history.rotate_left(1);
            if let Some(last) = self.model.telemetry.net_up_history.last_mut() {
                let step = (self.tick_count % 5) as u8;
                let jitter = (f32::from(step) - 2.0) * 0.03;
                *last = (*last + jitter).clamp(0.10, 0.56);
            }
        }

        if let Some(last_down) = self.model.telemetry.net_down_history.last().copied() {
            let mbps = 18.0 + last_down * 42.0;
            self.model.telemetry.net_down_label = format!("{mbps:.1} MB/s");
        }
        if let Some(last_up) = self.model.telemetry.net_up_history.last().copied() {
            let mbps = 2.0 + last_up * 11.0;
            self.model.telemetry.net_up_label = format!("{mbps:.1} MB/s");
        }

        if self.model.media.playing {
            self.model.media.progress = (self.model.media.progress + 0.012) % 1.0;
        }
    }
}

/// Opens a live interactive Win32 desktop window rendering the Caelestia UI shell
/// and runs its message loop until closed.
///
/// # Errors
/// Returns a descriptive error string if Win32 window class registration or window creation fails.
pub fn run_interactive_window(opts: WindowOpts) -> Result<(), String> {
    let class_name = w!("HyprWinCaelestiaShellWindow");
    // SAFETY: Standard Win32 predefined arrow cursor handle lookup.
    let cursor =
        unsafe { LoadCursorW(None, IDC_ARROW) }.map_err(|e| format!("LoadCursorW failed: {e}"))?;

    #[allow(clippy::cast_possible_truncation)]
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        hInstance: HINSTANCE::default(),
        hCursor: cursor,
        lpszClassName: class_name,
        ..WNDCLASSEXW::default()
    };

    // SAFETY: `wc` is stack-pinned and properly initialized with `cbSize`.
    let atom = unsafe { RegisterClassExW(&raw const wc) };
    if atom == 0 {
        return Err("RegisterClassExW failed".to_string());
    }

    let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
    #[allow(clippy::cast_possible_wrap)]
    let mut win_rect = RECT {
        left: 0,
        top: 0,
        right: opts.width as i32,
        bottom: opts.height as i32,
    };
    // SAFETY: `win_rect` is a valid mutable `RECT` for window frame expansion.
    let _ = unsafe { AdjustWindowRectEx(&raw mut win_rect, style, false, WINDOW_EX_STYLE(0)) };
    let win_w = win_rect.right - win_rect.left;
    let win_h = win_rect.bottom - win_rect.top;

    // SAFETY: Creates a standard top-level Win32 window with no menu or external handle refs.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("HyprWin — Caelestia Shell"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            win_w,
            win_h,
            None,
            None,
            None,
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

    let mut state = Box::new(WindowState {
        width: opts.width.max(640),
        height: opts.height.max(480),
        scheme: opts.scheme,
        shell_cfg: opts.shell_cfg,
        model: opts.model,
        font_ui: opts.font_ui,
        font_bold: opts.font_bold,
        font_mono: opts.font_mono,
        last_list: PaintList::new(opts.width.max(640), opts.height.max(480)),
        bgra_buf: Vec::new(),
        dragging_slider: false,
        tick_count: 0,
    });
    state.rerender(hwnd);

    let state_ptr = Box::into_raw(state);
    // SAFETY: Stores ownership pointer in `GWLP_USERDATA`; freed in `WM_NCDESTROY`.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize) };

    // SAFETY: Standard window show, initial paint, and periodic 1s live timer setup.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let _ = SetTimer(hwnd, TIMER_TICK_ID, 1000, None);
        if let Some(ms) = opts.auto_close_ms {
            let _ = SetTimer(hwnd, TIMER_AUTOCLOSE_ID, ms.max(100), None);
        }
    }

    let mut msg = MSG::default();
    loop {
        // SAFETY: Standard Win32 message loop for the current thread's window queue.
        let status = unsafe { GetMessageW(&raw mut msg, None, 0, 0) };
        if status.0 <= 0 {
            break;
        }
        // SAFETY: Translates virtual keys to `WM_CHAR` and dispatches to `wnd_proc`.
        unsafe {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }

    Ok(())
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn decode_xy(lparam: LPARAM) -> (f32, f32) {
    let raw = lparam.0 as u32;
    let x = ((raw & 0xFFFF) as u16).cast_signed();
    let y = (((raw >> 16) & 0xFFFF) as u16).cast_signed();
    (f32::from(x), f32::from(y))
}

unsafe fn state_mut<'a>(hwnd: HWND) -> Option<&'a mut WindowState> {
    // SAFETY: Caller ensures `hwnd` is alive and any pointer in `GWLP_USERDATA` is uniquely accessed on UI thread.
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WindowState;
    if raw.is_null() {
        None
    } else {
        // SAFETY: Non-null pointer set in `run_interactive_window` and cleared in `WM_NCDESTROY`.
        Some(unsafe { &mut *raw })
    }
}

fn handle_paint(hwnd: HWND, state: &WindowState) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: Paired `BeginPaint` / `EndPaint` for `hwnd` during `WM_PAINT`.
    let hdc = unsafe { BeginPaint(hwnd, &raw mut ps) };
    if !state.bgra_buf.is_empty() {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: state.width as i32,
                biHeight: -(state.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD::default(); 1],
        };
        #[allow(clippy::cast_possible_wrap)]
        let w_i32 = state.width as i32;
        #[allow(clippy::cast_possible_wrap)]
        let h_i32 = state.height as i32;
        // SAFETY: `bgra_buf` contains `width * height * 4` bytes matching top-down 32bpp `bmi`.
        unsafe {
            let _ = StretchDIBits(
                hdc,
                0,
                0,
                w_i32,
                h_i32,
                0,
                0,
                w_i32,
                h_i32,
                Some(state.bgra_buf.as_ptr().cast::<c_void>()),
                &raw const bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
    // SAFETY: Matches `BeginPaint` above.
    let _ = unsafe { EndPaint(hwnd, &raw const ps) };
}

fn handle_char(hwnd: HWND, state: &mut WindowState, ch_code: u32) {
    match ch_code {
        0x08 => {
            if !state.model.launcher_query.is_empty() {
                state.model.launcher_query.pop();
                state.rerender(hwnd);
            }
        }
        0x1B => {
            if state.model.launcher_query.is_empty() {
                if state
                    .model
                    .shell_state
                    .is_drawer_open(DrawerTarget::Launcher)
                {
                    state
                        .model
                        .shell_state
                        .toggle_drawer(DrawerTarget::Launcher);
                }
            } else {
                state.model.launcher_query.clear();
            }
            state.rerender(hwnd);
        }
        0x09 => {
            let idx = DashboardTab::ALL
                .iter()
                .position(|t| *t == state.model.dashboard_tab)
                .map_or(0, |i| (i + 1) % DashboardTab::ALL.len());
            state.model.dashboard_tab = DashboardTab::ALL[idx];
            state.rerender(hwnd);
        }
        0x20..=0x7E => {
            if state.model.launcher_query.len() < 32
                && let Some(ch) = char::from_u32(ch_code)
            {
                state.model.launcher_query.push(ch);
                state.rerender(hwnd);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            // SAFETY: Accessed exclusively on the Win32 UI thread.
            if let Some(state) = unsafe { state_mut(hwnd) } {
                handle_paint(hwnd, state);
                return LRESULT(0);
            }
            // SAFETY: Default handling if `GWLP_USERDATA` is not yet attached.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONDOWN => {
            // SAFETY: Accessed exclusively on the Win32 UI thread.
            if let Some(state) = unsafe { state_mut(hwnd) } {
                let (x, y) = decode_xy(lparam);
                if let Some(region) = state.last_list.hit_test(x, y)
                    && matches!(
                        region.id,
                        ComponentId::AudioVolumeSlider | ComponentId::DashboardMediaScrub
                    )
                {
                    state.dragging_slider = true;
                }
                if state.model.click_at(&state.last_list, x, y).is_some() {
                    state.rerender(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            // SAFETY: Accessed exclusively on the Win32 UI thread.
            if let Some(state) = unsafe { state_mut(hwnd) }
                && state.dragging_slider
                && (wparam.0 & 1) != 0
            {
                let (x, y) = decode_xy(lparam);
                if state.model.click_at(&state.last_list, x, y).is_some() {
                    state.rerender(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            // SAFETY: Accessed exclusively on the Win32 UI thread.
            if let Some(state) = unsafe { state_mut(hwnd) } {
                state.dragging_slider = false;
            }
            LRESULT(0)
        }
        WM_CHAR => {
            // SAFETY: Accessed exclusively on the Win32 UI thread.
            if let Some(state) = unsafe { state_mut(hwnd) } {
                #[allow(clippy::cast_possible_truncation)]
                handle_char(hwnd, state, wparam.0 as u32);
            }
            LRESULT(0)
        }
        WM_SIZE => {
            // SAFETY: Accessed exclusively on the Win32 UI thread.
            if let Some(state) = unsafe { state_mut(hwnd) } {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let raw = lparam.0 as u32;
                let new_w = raw & 0xFFFF;
                let new_h = (raw >> 16) & 0xFFFF;
                if new_w >= 640 && new_h >= 480 && (new_w != state.width || new_h != state.height) {
                    state.width = new_w;
                    state.height = new_h;
                    state.rerender(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_AUTOCLOSE_ID {
                // SAFETY: Valid HWND closing after requested timeout.
                let _ = unsafe { DestroyWindow(hwnd) };
                return LRESULT(0);
            }
            if wparam.0 == TIMER_TICK_ID {
                // SAFETY: Accessed exclusively on the Win32 UI thread.
                if let Some(state) = unsafe { state_mut(hwnd) } {
                    state.advance_tick();
                    state.rerender(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: Kills timers owned by `hwnd` and signals loop exit.
            unsafe {
                let _ = KillTimer(hwnd, TIMER_TICK_ID);
                let _ = KillTimer(hwnd, TIMER_AUTOCLOSE_ID);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            // SAFETY: Reclaims owned `WindowState` allocated via `Box::into_raw` and zeroes slot.
            unsafe {
                let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
                if !raw.is_null() {
                    let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(raw));
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        _ => {
            // SAFETY: Standard Win32 default message handler.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
