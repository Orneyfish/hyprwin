//! Platform abstraction layer isolating all OS/Win32 FFI behind [`PlatformBackend`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;

use hyprwin_core::{ConnectedMonitor, Insets, MonitorId, PhysicalRect, WindowId};

/// Snapshot of a native OS top-level window discovered during enumeration.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct PlatformWindow {
    pub id: WindowId,
    pub pid: u32,
    pub class_name: String,
    pub title: String,
    pub process_name: String,
    pub outer_rect: PhysicalRect,
    /// Difference between `GetWindowRect` and `DWMWA_EXTENDED_FRAME_BOUNDS` (invisible ~7px Win11 border).
    pub frame_insets: Insets,
    pub is_elevated: bool,
    pub is_exclusive_fullscreen: bool,
    /// `true` when `DWMWA_CLOAKED` has `DWM_CLOAKED_SHELL` (Windows-owned suspended UWP ghost).
    pub is_cloaked_by_shell: bool,
    pub is_tool_window: bool,
    pub is_hung: bool,
}

/// Returns `true` if a discovered OS window is eligible for `HyprWin` management.
///
/// Filters out Windows-cloaked UWP ghost frames (`DWM_CLOAKED_SHELL`) and tool windows.
pub const fn is_manageable_window(win: &PlatformWindow) -> bool {
    !win.is_cloaked_by_shell && !win.is_tool_window
}

/// Event-driven notifications delivered from `MsgWaitForMultipleObjectsEx` / `WinEvent` hooks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformEvent {
    WindowCreated(PlatformWindow),
    WindowDestroyed(WindowId),
    WindowFocused(WindowId),
    WindowMoved(WindowId, PhysicalRect),
    DisplayChanged,
    PowerStateChanged { is_charging: bool },
    HotkeyTriggered(String),
    ShutdownRequested,
}

/// Out-of-process shared-memory cloak ledger model (`CreateFileMappingW` in `hyprwin --watchdog`).
///
/// Records `(WindowId, pid)` pairs for every window cloaked by the daemon so that
/// even `TerminateProcess` or an access violation results in full uncloaking.
#[derive(Debug, Default, Clone)]
pub struct CloakLedger {
    entries: HashMap<WindowId, u32>,
}

impl CloakLedger {
    /// Creates an empty cloak ledger.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `window` (owned by `pid`) as cloaked by `HyprWin`.
    pub fn record(&mut self, window: WindowId, pid: u32) {
        self.entries.insert(window, pid);
    }

    /// Removes `window` from the ledger upon explicit uncloak or destruction.
    pub fn remove(&mut self, window: WindowId) {
        self.entries.remove(&window);
    }

    /// Drains all recorded `(WindowId, pid)` entries for crash recovery.
    pub fn drain_all(&mut self) -> Vec<(WindowId, u32)> {
        self.entries.drain().collect()
    }

    /// Returns the number of windows currently recorded as cloaked.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no cloaked windows are tracked.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Errors returned by [`PlatformBackend`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    AccessDenied(WindowId),
    WindowHung(WindowId),
    WindowNotFound(WindowId),
    UnsupportedOnHost(&'static str),
    SystemError(String),
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AccessDenied(id) => write!(f, "UIPI access denied for window {}", id.0),
            Self::WindowHung(id) => write!(f, "window {} is hung (`IsHungAppWindow`)", id.0),
            Self::WindowNotFound(id) => write!(f, "window {} no longer exists", id.0),
            Self::UnsupportedOnHost(msg) => write!(f, "unsupported on host platform: {msg}"),
            Self::SystemError(msg) => write!(f, "platform error: {msg}"),
        }
    }
}

impl std::error::Error for PlatformError {}

/// Abstraction over Win32/DWM window manipulation, events, and shell integration.
pub trait PlatformBackend {
    /// Enumerates connected displays (`EnumDisplayMonitors` + `QueryDisplayConfig`).
    ///
    /// # Errors
    /// Returns [`PlatformError`] if display enumeration fails.
    fn enumerate_monitors(&self) -> Result<Vec<ConnectedMonitor>, PlatformError>;

    /// Drains pending OS events into `out` without busy-polling.
    ///
    /// # Errors
    /// Returns [`PlatformError`] if event retrieval fails.
    fn poll_events(&mut self, out: &mut Vec<PlatformEvent>) -> Result<(), PlatformError>;

    /// Atomically repositions a batch of windows (`BeginDeferWindowPos` / `SWP_ASYNCWINDOWPOS`).
    ///
    /// # Errors
    /// Returns [`PlatformError`] on UIPI denial or unrecoverable Win32 failure.
    fn apply_window_rects(
        &mut self,
        placements: &[(WindowId, PhysicalRect)],
    ) -> Result<(), PlatformError>;

    /// Cloaks or uncloaks a window (`DWMWA_CLOAK`) and updates the watchdog [`CloakLedger`].
    ///
    /// # Errors
    /// Returns [`PlatformError`] if the cloak attribute cannot be updated.
    fn set_window_cloaked(
        &mut self,
        id: WindowId,
        pid: u32,
        cloaked: bool,
    ) -> Result<(), PlatformError>;

    /// Restores all cloaked windows recorded in the ledger, returning the count restored.
    ///
    /// # Errors
    /// Returns [`PlatformError`] if uncloaking fails.
    fn uncloak_all(&mut self) -> Result<usize, PlatformError>;

    /// Updates monitor work area (`SPI_SETWORKAREA`) for `AppBar` / shell spacing.
    ///
    /// # Errors
    /// Returns [`PlatformError`] if updating work area fails.
    fn set_work_area(
        &mut self,
        monitor: MonitorId,
        area: PhysicalRect,
    ) -> Result<(), PlatformError>;

    /// Reports whether `HyprWin` is registered as the active `Winlogon\Shell` replacement.
    fn is_explorer_shell_replaced(&self) -> bool;
}

/// Deterministic Win32 pathology simulator used for Linux CI, unit tests, and `--check-config`.
#[derive(Debug, Default)]
pub struct MockBackend {
    pub monitors: Vec<ConnectedMonitor>,
    pub rects: HashMap<WindowId, PhysicalRect>,
    pub work_areas: HashMap<MonitorId, PhysicalRect>,
    pub cloaked: HashSet<WindowId>,
    pub ledger: CloakLedger,
    pub elevated_windows: HashSet<WindowId>,
    pub hung_windows: HashSet<WindowId>,
    pub pending_events: VecDeque<PlatformEvent>,
    pub apply_batches: Vec<Vec<(WindowId, PhysicalRect)>>,
    pub explorer_replaced: bool,
}

impl MockBackend {
    /// Creates a mock backend pre-populated with a laptop + external monitor desk setup.
    pub fn with_default_monitors() -> Self {
        Self {
            monitors: vec![
                ConnectedMonitor {
                    id: MonitorId(2),
                    name: "DP-1".to_string(),
                    is_internal: false,
                    width: 2560,
                    height: 1440,
                    refresh_mhz: 165_000,
                    dpi_scale: 1.0,
                },
                ConnectedMonitor {
                    id: MonitorId(1),
                    name: "BOE 0x0A69".to_string(),
                    is_internal: true,
                    width: 1920,
                    height: 1200,
                    refresh_mhz: 165_000,
                    dpi_scale: 1.25,
                },
            ],
            rects: HashMap::new(),
            work_areas: HashMap::new(),
            cloaked: HashSet::new(),
            ledger: CloakLedger::new(),
            elevated_windows: HashSet::new(),
            hung_windows: HashSet::new(),
            pending_events: VecDeque::new(),
            apply_batches: Vec::new(),
            explorer_replaced: false,
        }
    }

    /// Simulates abnormal daemon termination (`TerminateProcess`) where `Drop` never runs
    /// and the out-of-process watchdog drains the shared-memory [`CloakLedger`].
    pub fn simulate_watchdog_crash_recovery(&mut self) -> usize {
        let entries = self.ledger.drain_all();
        let count = entries.len();
        for (win, _pid) in entries {
            self.cloaked.remove(&win);
        }
        self.work_areas.clear();
        count
    }
}

impl PlatformBackend for MockBackend {
    fn enumerate_monitors(&self) -> Result<Vec<ConnectedMonitor>, PlatformError> {
        Ok(self.monitors.clone())
    }

    fn poll_events(&mut self, out: &mut Vec<PlatformEvent>) -> Result<(), PlatformError> {
        out.clear();
        while let Some(ev) = self.pending_events.pop_front() {
            out.push(ev);
        }
        Ok(())
    }

    fn apply_window_rects(
        &mut self,
        placements: &[(WindowId, PhysicalRect)],
    ) -> Result<(), PlatformError> {
        let mut applied = Vec::with_capacity(placements.len());
        for &(id, rect) in placements {
            if self.elevated_windows.contains(&id) {
                return Err(PlatformError::AccessDenied(id));
            }
            if self.hung_windows.contains(&id) {
                // Hung windows are skipped cleanly without stalling the compositor thread
                continue;
            }
            self.rects.insert(id, rect);
            applied.push((id, rect));
        }
        self.apply_batches.push(applied);
        Ok(())
    }

    fn set_window_cloaked(
        &mut self,
        id: WindowId,
        pid: u32,
        cloaked: bool,
    ) -> Result<(), PlatformError> {
        if self.elevated_windows.contains(&id) {
            return Err(PlatformError::AccessDenied(id));
        }
        if cloaked {
            self.cloaked.insert(id);
            self.ledger.record(id, pid);
        } else {
            self.cloaked.remove(&id);
            self.ledger.remove(id);
        }
        Ok(())
    }

    fn uncloak_all(&mut self) -> Result<usize, PlatformError> {
        Ok(self.simulate_watchdog_crash_recovery())
    }

    fn set_work_area(
        &mut self,
        monitor: MonitorId,
        area: PhysicalRect,
    ) -> Result<(), PlatformError> {
        self.work_areas.insert(monitor, area);
        Ok(())
    }

    fn is_explorer_shell_replaced(&self) -> bool {
        self.explorer_replaced
    }
}

#[cfg(target_os = "windows")]
pub mod windows_backend {
    //! Native Windows Win32/DWM/Shell backend.
    //!
    //! All raw `HANDLE`/`HWND`/`HHOOK`/`HWINEVENTHOOK` resources introduced here
    //! must be wrapped in RAII `Drop` guards with explicit `// SAFETY:` invariants.

    use super::{
        ConnectedMonitor, MonitorId, PhysicalRect, PlatformBackend, PlatformError, PlatformEvent,
        WindowId,
    };

    /// Windows Win32/DWM backend stub ready for Milestone 1 implementation.
    #[derive(Debug, Default)]
    pub struct WindowsBackend;

    impl PlatformBackend for WindowsBackend {
        fn enumerate_monitors(&self) -> Result<Vec<ConnectedMonitor>, PlatformError> {
            Err(PlatformError::UnsupportedOnHost(
                "WindowsBackend::enumerate_monitors not yet wired",
            ))
        }

        fn poll_events(&mut self, _out: &mut Vec<PlatformEvent>) -> Result<(), PlatformError> {
            Err(PlatformError::UnsupportedOnHost(
                "WindowsBackend::poll_events not yet wired",
            ))
        }

        fn apply_window_rects(
            &mut self,
            _placements: &[(WindowId, PhysicalRect)],
        ) -> Result<(), PlatformError> {
            Err(PlatformError::UnsupportedOnHost(
                "WindowsBackend::apply_window_rects not yet wired",
            ))
        }

        fn set_window_cloaked(
            &mut self,
            _id: WindowId,
            _pid: u32,
            _cloaked: bool,
        ) -> Result<(), PlatformError> {
            Err(PlatformError::UnsupportedOnHost(
                "WindowsBackend::set_window_cloaked not yet wired",
            ))
        }

        fn uncloak_all(&mut self) -> Result<usize, PlatformError> {
            Ok(0)
        }

        fn set_work_area(
            &mut self,
            _monitor: MonitorId,
            _area: PhysicalRect,
        ) -> Result<(), PlatformError> {
            Err(PlatformError::UnsupportedOnHost(
                "WindowsBackend::set_work_area not yet wired",
            ))
        }

        fn is_explorer_shell_replaced(&self) -> bool {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchdog_recovers_all_cloaked_windows_from_ledger_after_crash() -> Result<(), PlatformError>
    {
        let mut backend = MockBackend::with_default_monitors();
        backend.set_work_area(MonitorId(1), PhysicalRect::new(0, 32, 1920, 1168))?;

        let w1 = WindowId(101);
        let w2 = WindowId(102);
        backend.set_window_cloaked(w1, 4001, true)?;
        backend.set_window_cloaked(w2, 4002, true)?;
        assert_eq!(backend.ledger.len(), 2);

        let restored = backend.simulate_watchdog_crash_recovery();
        assert_eq!(restored, 2);
        assert!(backend.cloaked.is_empty());
        assert!(backend.ledger.is_empty());
        assert!(backend.work_areas.is_empty());
        Ok(())
    }

    #[test]
    fn uipi_elevated_window_returns_access_denied_and_hung_windows_are_skipped()
    -> Result<(), PlatformError> {
        let mut backend = MockBackend::with_default_monitors();
        let elevated = WindowId(500);
        let hung = WindowId(501);
        let healthy = WindowId(502);

        backend.elevated_windows.insert(elevated);
        backend.hung_windows.insert(hung);

        assert_eq!(
            backend.set_window_cloaked(elevated, 9000, true),
            Err(PlatformError::AccessDenied(elevated))
        );

        let target_rect = PhysicalRect::new(0, 0, 960, 1200);
        backend.apply_window_rects(&[(hung, target_rect), (healthy, target_rect)])?;
        assert!(!backend.rects.contains_key(&hung));
        assert_eq!(backend.rects.get(&healthy), Some(&target_rect));
        Ok(())
    }

    #[test]
    fn filters_out_dwm_cloaked_shell_uwp_ghosts_and_tool_windows() {
        let uwp_ghost = PlatformWindow {
            id: WindowId(1),
            pid: 100,
            class_name: "ApplicationFrameWindow".to_string(),
            title: "Settings".to_string(),
            process_name: "ApplicationFrameHost.exe".to_string(),
            outer_rect: PhysicalRect::new(0, 0, 800, 600),
            frame_insets: Insets::new(0, 7, 7, 7),
            is_elevated: false,
            is_exclusive_fullscreen: false,
            is_cloaked_by_shell: true,
            is_tool_window: false,
            is_hung: false,
        };
        assert!(!is_manageable_window(&uwp_ghost));
    }
}
