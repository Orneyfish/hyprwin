//! Lock-free dedicated `WH_KEYBOARD_LL` thread and `SetWinEventHook` lifecycle monitors.
//!
//! Keyboard events are pushed into a fixed-size atomic ring buffer without allocations or locks
//! so the low-level keyboard hook never approaches Windows' `LowLevelHooksTimeout`.

use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use hyprwin_core::{Insets, PhysicalRect, WindowId};

use crate::{PlatformError, PlatformEvent, PlatformWindow};
use windows::Win32::Foundation::{HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, CallNextHookEx, DispatchMessageW, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_CREATE,
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_UNCLOAKED,
    EVENT_SYSTEM_FOREGROUND, GetMessageW, GetWindowRect, GetWindowThreadProcessId, HC_ACTION,
    HHOOK, KBDLLHOOKSTRUCT, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, OBJID_WINDOW,
    PM_REMOVE, PeekMessageW, PostThreadMessageW, QS_ALLINPUT, SetWindowsHookExW, TranslateMessage,
    WH_KEYBOARD_LL, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_HOTKEY, WM_KEYDOWN, WM_QUIT,
    WM_SYSKEYDOWN,
};

use super::{SafeHook, SafeWinEventHook, dwm, id_from_hwnd, map_win32_error};

const KEY_RING_CAP: usize = 256;
const WIN_RING_CAP: usize = 512;

/// Lock-free single-producer/single-consumer ring buffer for compact keyboard events.
struct AtomicKeyRing {
    slots: [AtomicU64; KEY_RING_CAP],
    head: AtomicUsize,
    tail: AtomicUsize,
}

impl AtomicKeyRing {
    const fn new() -> Self {
        Self {
            slots: [const { AtomicU64::new(0) }; KEY_RING_CAP],
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    fn push(&self, vk_code: u32, is_down: bool) {
        let head = self.head.load(Ordering::Relaxed);
        let next = (head + 1) % KEY_RING_CAP;
        if next == self.tail.load(Ordering::Acquire) {
            // Ring full: drop newest event rather than blocking the OS hook thread.
            return;
        }
        let packed = (u64::from(vk_code) << 1) | u64::from(is_down);
        self.slots[head].store(packed, Ordering::Relaxed);
        self.head.store(next, Ordering::Release);
    }

    fn pop(&self) -> Option<(u32, bool)> {
        let tail = self.tail.load(Ordering::Relaxed);
        if tail == self.head.load(Ordering::Acquire) {
            return None;
        }
        let packed = self.slots[tail].load(Ordering::Relaxed);
        self.tail
            .store((tail + 1) % KEY_RING_CAP, Ordering::Release);
        let vk_code = u32::try_from(packed >> 1).unwrap_or(0);
        let is_down = (packed & 1) != 0;
        Some((vk_code, is_down))
    }
}

/// Lock-free ring buffer for `WinEvent` notifications (`(event_id, hwnd_raw)`).
struct AtomicWinEventRing {
    events: [AtomicU32; WIN_RING_CAP],
    hwnds: [AtomicU64; WIN_RING_CAP],
    head: AtomicUsize,
    tail: AtomicUsize,
}

impl AtomicWinEventRing {
    const fn new() -> Self {
        Self {
            events: [const { AtomicU32::new(0) }; WIN_RING_CAP],
            hwnds: [const { AtomicU64::new(0) }; WIN_RING_CAP],
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    fn push(&self, event: u32, hwnd: u64) {
        let head = self.head.load(Ordering::Relaxed);
        let next = (head + 1) % WIN_RING_CAP;
        if next == self.tail.load(Ordering::Acquire) {
            return;
        }
        self.events[head].store(event, Ordering::Relaxed);
        self.hwnds[head].store(hwnd, Ordering::Relaxed);
        self.head.store(next, Ordering::Release);
    }

    fn pop(&self) -> Option<(u32, u64)> {
        let tail = self.tail.load(Ordering::Relaxed);
        if tail == self.head.load(Ordering::Acquire) {
            return None;
        }
        let event = self.events[tail].load(Ordering::Relaxed);
        let hwnd = self.hwnds[tail].load(Ordering::Relaxed);
        self.tail
            .store((tail + 1) % WIN_RING_CAP, Ordering::Release);
        Some((event, hwnd))
    }
}

static KEY_RING: AtomicKeyRing = AtomicKeyRing::new();
static WIN_EVENT_RING: AtomicWinEventRing = AtomicWinEventRing::new();

/// Dedicated OS thread hosting `WH_KEYBOARD_LL` with its own message pump and RAII teardown.
pub struct KeyboardHookThread {
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}

impl KeyboardHookThread {
    /// Spawns the dedicated `WH_KEYBOARD_LL` thread and waits for hook installation.
    ///
    /// # Errors
    /// Returns [`PlatformError::SystemError`] if thread spawn or `SetWindowsHookExW` fails.
    pub fn spawn() -> Result<Self, PlatformError> {
        let (tx, rx) = mpsc::sync_channel::<Result<u32, String>>(1);
        let join = thread::Builder::new()
            .name("hyprwin-kbd-hook".to_string())
            .spawn(move || keyboard_hook_thread_main(&tx))
            .map_err(|err| {
                PlatformError::SystemError(format!("failed to spawn WH_KEYBOARD_LL thread: {err}"))
            })?;

        match rx.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                join: Some(join),
            }),
            Ok(Err(err)) => {
                let _ = join.join();
                Err(PlatformError::SystemError(err))
            }
            Err(_) => {
                let _ = join.join();
                Err(PlatformError::SystemError(
                    "WH_KEYBOARD_LL thread exited before hook registration".to_string(),
                ))
            }
        }
    }
}

impl fmt::Debug for KeyboardHookThread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyboardHookThread")
            .field("thread_id", &self.thread_id)
            .finish_non_exhaustive()
    }
}

impl Drop for KeyboardHookThread {
    fn drop(&mut self) {
        if self.thread_id != 0 {
            // SAFETY: `self.thread_id` belongs to the dedicated `WH_KEYBOARD_LL` thread, and
            // posting `WM_QUIT` cleanly terminates its `GetMessageW` loop so `SafeHook` drops.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

fn keyboard_hook_thread_main(tx: &mpsc::SyncSender<Result<u32, String>>) {
    // SAFETY: `GetCurrentThreadId` has no preconditions and returns the OS thread ID.
    let tid = unsafe { GetCurrentThreadId() };

    // Force creation of the thread message queue before signaling readiness, and install the
    // low-level keyboard hook (`hmod = None`, `dwThreadId = 0`).
    // SAFETY: `low_level_keyboard_proc` is a valid `HOOKPROC` and `SafeHook` guarantees
    // `UnhookWindowsHookEx` runs before this thread exits.
    let hook_res = unsafe {
        SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(low_level_keyboard_proc),
            None::<&HINSTANCE>,
            0,
        )
    };
    let Ok(raw_hook) = hook_res else {
        let err = hook_res.err().map_or_else(
            || "SetWindowsHookExW(WH_KEYBOARD_LL) failed".to_string(),
            |e| format!("SetWindowsHookExW(WH_KEYBOARD_LL): {e}"),
        );
        let _ = tx.send(Err(err));
        return;
    };
    let Some(_hook_guard) = SafeHook::new(raw_hook) else {
        let _ = tx.send(Err(
            "SetWindowsHookExW(WH_KEYBOARD_LL) returned invalid HHOOK".to_string(),
        ));
        return;
    };

    if tx.send(Ok(tid)).is_err() {
        return;
    }

    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` is a valid stack `MSG` struct; `GetMessageW` blocks until a message or
        // `WM_QUIT` arrives (returns 0 on `WM_QUIT`, -1 on error).
        let status = unsafe { GetMessageW(&raw mut msg, None::<&HWND>, 0, 0) };
        if status.0 <= 0 {
            break;
        }
        // SAFETY: `msg` was populated by `GetMessageW`.
        unsafe {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
}

unsafe extern "system" fn low_level_keyboard_proc(
    ncode: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if ncode >= i32::try_from(HC_ACTION).unwrap_or(0) && lparam.0 != 0 {
        let msg_id = u32::try_from(wparam.0).unwrap_or(0);
        let is_down = msg_id == WM_KEYDOWN || msg_id == WM_SYSKEYDOWN;
        // SAFETY: When `ncode == HC_ACTION` in `WH_KEYBOARD_LL`, Win32 guarantees `lparam`
        // points to a valid `KBDLLHOOKSTRUCT` for the duration of the callback.
        let kbd = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        KEY_RING.push(kbd.vkCode, is_down);
    }
    // SAFETY: Passes hook notification immediately to the next hook in the chain.
    unsafe { CallNextHookEx(None::<&HHOOK>, ncode, wparam, lparam) }
}

/// Combined `WH_KEYBOARD_LL` + `SetWinEventHook` event source for the main compositor loop.
#[derive(Debug)]
pub struct EventPump {
    _kbd_thread: KeyboardHookThread,
    _fg_hook: SafeWinEventHook,
    _obj_hook: SafeWinEventHook,
}

impl EventPump {
    /// Starts the dedicated `WH_KEYBOARD_LL` thread and installs out-of-context `WinEvent` hooks.
    ///
    /// # Errors
    /// Returns [`PlatformError::SystemError`] if keyboard or `WinEvent` hook installation fails.
    pub fn start() -> Result<Self, PlatformError> {
        let kbd_thread = KeyboardHookThread::spawn()?;
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;

        // SAFETY: `win_event_proc` is a valid `WINEVENTPROC` and `WINEVENT_OUTOFCONTEXT` delivers
        // events asynchronously to the calling thread's message queue without DLL injection.
        let fg_raw = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None::<&HMODULE>,
                Some(win_event_proc),
                0,
                0,
                flags,
            )
        };
        let fg_hook = SafeWinEventHook::new(fg_raw).ok_or_else(|| {
            PlatformError::SystemError(
                "SetWinEventHook(EVENT_SYSTEM_FOREGROUND) failed".to_string(),
            )
        })?;

        // SAFETY: Same as above, covering `EVENT_OBJECT_CREATE` through `EVENT_OBJECT_UNCLOAKED`.
        let obj_raw = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_UNCLOAKED,
                None::<&HMODULE>,
                Some(win_event_proc),
                0,
                0,
                flags,
            )
        };
        let obj_hook = SafeWinEventHook::new(obj_raw).ok_or_else(|| {
            PlatformError::SystemError(
                "SetWinEventHook(EVENT_OBJECT_CREATE..UNCLOAKED) failed".to_string(),
            )
        })?;

        Ok(Self {
            _kbd_thread: kbd_thread,
            _fg_hook: fg_hook,
            _obj_hook: obj_hook,
        })
    }

    /// Sleeps efficiently via `MsgWaitForMultipleObjectsEx` until OS input/events arrive or
    /// `timeout_ms` elapses (avoiding busy-polling).
    pub fn wait_for_events(&self, timeout_ms: u32) {
        // SAFETY: `MsgWaitForMultipleObjectsEx` with `None` handles waits on the thread's
        // message/input queue until `QS_ALLINPUT` is signaled or `timeout_ms` expires.
        let _ = unsafe {
            MsgWaitForMultipleObjectsEx(None, timeout_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
    }

    /// Pumps queued thread messages (`PeekMessageW`) and drains lock-free ring buffers into `out`.
    pub fn poll_events(&mut self, out: &mut Vec<PlatformEvent>) {
        let mut msg = MSG::default();
        // SAFETY: Drains already-queued thread messages (`WinEvent` callbacks, `WM_HOTKEY`)
        // without blocking.
        while unsafe { PeekMessageW(&raw mut msg, None::<&HWND>, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_HOTKEY {
                out.push(PlatformEvent::HotkeyTriggered(
                    "CTRL+ALT+Backspace".to_string(),
                ));
            } else if msg.message == WM_QUIT {
                out.push(PlatformEvent::ShutdownRequested);
            }
            // SAFETY: `msg` was retrieved by `PeekMessageW`.
            unsafe {
                let _ = TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }

        while let Some((vk_code, is_down)) = KEY_RING.pop() {
            if is_down {
                out.push(PlatformEvent::HotkeyTriggered(format!("vk:{vk_code:#x}")));
            }
        }

        while let Some((event_id, hwnd_raw)) = WIN_EVENT_RING.pop() {
            if let Some(ev) = translate_win_event(event_id, hwnd_raw) {
                out.push(ev);
            }
        }
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    idobject: i32,
    idchild: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if hwnd.0.is_null()
        || idobject != OBJID_WINDOW.0
        || idchild != i32::try_from(CHILDID_SELF).unwrap_or(0)
    {
        return;
    }
    if matches!(
        event,
        EVENT_SYSTEM_FOREGROUND
            | EVENT_OBJECT_CREATE
            | EVENT_OBJECT_DESTROY
            | EVENT_OBJECT_LOCATIONCHANGE
            | EVENT_OBJECT_CLOAKED
            | EVENT_OBJECT_UNCLOAKED
    ) {
        WIN_EVENT_RING.push(event, id_from_hwnd(hwnd).0);
    }
}

fn translate_win_event(event_id: u32, hwnd_raw: u64) -> Option<PlatformEvent> {
    let id = WindowId(hwnd_raw);
    match event_id {
        EVENT_SYSTEM_FOREGROUND => Some(PlatformEvent::WindowFocused(id)),
        EVENT_OBJECT_DESTROY => Some(PlatformEvent::WindowDestroyed(id)),
        EVENT_OBJECT_LOCATIONCHANGE => {
            let rect = dwm::extended_frame_rect(id).ok()?;
            Some(PlatformEvent::WindowMoved(id, rect))
        }
        EVENT_OBJECT_CREATE | EVENT_OBJECT_UNCLOAKED => {
            let win = snapshot_window(id).ok()?;
            Some(PlatformEvent::WindowCreated(win))
        }
        _ => None,
    }
}

fn snapshot_window(id: WindowId) -> Result<PlatformWindow, PlatformError> {
    let hwnd = super::hwnd_from_id(id)?;
    let mut pid: u32 = 0;
    // SAFETY: `hwnd` was validated non-null and `pid` is a valid stack out-pointer.
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
    }

    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid writable `RECT` on the stack.
    unsafe { GetWindowRect(hwnd, &raw mut rect) }
        .map_err(|err| map_win32_error("GetWindowRect", &err))?;
    let outer_rect = PhysicalRect::new(
        rect.left,
        rect.top,
        rect.right.saturating_sub(rect.left).unsigned_abs(),
        rect.bottom.saturating_sub(rect.top).unsigned_abs(),
    );
    let frame_insets = dwm::compute_frame_insets(id).unwrap_or(Insets::all(0));
    let is_cloaked_by_shell = dwm::is_cloaked_by_shell(id).unwrap_or(false);
    let is_hung = dwm::is_hung_window(id).unwrap_or(false);

    Ok(PlatformWindow {
        id,
        pid,
        class_name: String::new(),
        title: String::new(),
        process_name: String::new(),
        outer_rect,
        frame_insets,
        is_elevated: false,
        is_exclusive_fullscreen: false,
        is_cloaked_by_shell,
        is_tool_window: false,
        is_hung,
    })
}
