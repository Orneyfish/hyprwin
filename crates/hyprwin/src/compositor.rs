//! Core `HyprWin` compositor runtime tying together configuration, rules,
//! keybinds, Dwindle tiling, workspaces, shell drawers, idle tracking, and
//! [`PlatformBackend`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::path::PathBuf;

use hyprwin_core::{
    DispatchCommand, DrawerTarget, DwindleTree, GeomExprError, GeomVars, IdleAction, IdleMachine,
    Insets, IpcEvent, IpcRequest, IpcResponse, KeybindCombo, KeybindEntry, KeybindParseError,
    KeybindTable, MonitorId, MonitorLayout, MonitorSummary, PhysicalRect, ShellConfig,
    ShellConfigError, ShellState, WindowId, WindowQuery, WindowRuleEngine, WindowRuleError,
    WindowRuleInput, WorkspaceId, WorkspaceManager, WorkspaceSummary, eval_geom_expr,
    resolve_monitors,
};
use hyprwin_lua::{
    CompiledAction, ConfigLoadError, ConfigLoader, ConfigValidationError, HyprConfig, KeybindSpec,
    WindowRuleSpec,
};
use hyprwin_win32::{
    PlatformBackend, PlatformError, PlatformEvent, PlatformWindow, is_manageable_window,
};

/// Errors produced by [`CompositorEngine`] initialization, event handling, or config reload.
#[derive(Debug)]
pub enum CompositorError {
    /// Invalid configuration invariants.
    Validation(ConfigValidationError),
    /// Failed to load Lua configuration.
    ConfigLoad(ConfigLoadError),
    /// Failed to parse shell JSON configuration.
    ShellConfig(ShellConfigError),
    /// Invalid regex inside a declarative window rule.
    WindowRule(WindowRuleError),
    /// Invalid geometry expression inside a matching window rule.
    GeomExpr(GeomExprError),
    /// Invalid keybind combination string.
    KeybindParse(KeybindParseError),
    /// Failure returned by the underlying [`PlatformBackend`].
    Platform(PlatformError),
}

impl fmt::Display for CompositorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(err) => write!(f, "configuration validation error: {err}"),
            Self::ConfigLoad(err) => write!(f, "Lua configuration load error: {err}"),
            Self::ShellConfig(err) => write!(f, "shell configuration error: {err}"),
            Self::WindowRule(err) => write!(f, "window rule error: {err}"),
            Self::GeomExpr(err) => write!(f, "geometry expression error: {err}"),
            Self::KeybindParse(err) => write!(f, "keybind parse error: {err}"),
            Self::Platform(err) => write!(f, "platform backend error: {err}"),
        }
    }
}

impl std::error::Error for CompositorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Validation(err) => Some(err),
            Self::ConfigLoad(err) => Some(err),
            Self::ShellConfig(err) => Some(err),
            Self::WindowRule(err) => Some(err),
            Self::GeomExpr(err) => Some(err),
            Self::KeybindParse(err) => Some(err),
            Self::Platform(err) => Some(err),
        }
    }
}

impl From<ConfigValidationError> for CompositorError {
    fn from(value: ConfigValidationError) -> Self {
        Self::Validation(value)
    }
}

impl From<ConfigLoadError> for CompositorError {
    fn from(value: ConfigLoadError) -> Self {
        Self::ConfigLoad(value)
    }
}

impl From<ShellConfigError> for CompositorError {
    fn from(value: ShellConfigError) -> Self {
        Self::ShellConfig(value)
    }
}

impl From<WindowRuleError> for CompositorError {
    fn from(value: WindowRuleError) -> Self {
        Self::WindowRule(value)
    }
}

impl From<GeomExprError> for CompositorError {
    fn from(value: GeomExprError) -> Self {
        Self::GeomExpr(value)
    }
}

impl From<KeybindParseError> for CompositorError {
    fn from(value: KeybindParseError) -> Self {
        Self::KeybindParse(value)
    }
}

impl From<PlatformError> for CompositorError {
    fn from(value: PlatformError) -> Self {
        Self::Platform(value)
    }
}

/// Metadata tracked by [`CompositorEngine`] for each managed top-level window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedWindow {
    pub id: WindowId,
    pub pid: u32,
    pub frame_insets: Insets,
    pub is_floating: bool,
    pub is_pinned: bool,
    pub is_fullscreen: bool,
    pub assigned_workspace: WorkspaceId,
    pub monitor_id: MonitorId,
    pub title: String,
    pub class_name: String,
    pub process_name: String,
    /// Visual rectangle used when floating (or restored to floating).
    pub floating_rect: PhysicalRect,
}

/// Stateful `HyprWin` compositor engine wiring config, rules, keybinds, workspaces,
/// idle state machine, shell drawers, and a [`PlatformBackend`].
#[derive(Debug)]
pub struct CompositorEngine<B: PlatformBackend> {
    hypr_config: HyprConfig,
    shell_config: ShellConfig,
    hypr_config_path: Option<PathBuf>,
    shell_config_path: Option<PathBuf>,
    window_rules: WindowRuleEngine,
    keybinds: KeybindTable<CompiledAction>,
    workspaces: WorkspaceManager,
    tiled_trees: HashMap<WorkspaceId, DwindleTree>,
    idle_machine: IdleMachine,
    shell_state: ShellState,
    backend: B,
    monitors: Vec<MonitorLayout>,
    active_monitor: Option<MonitorId>,
    focused_window: Option<WindowId>,
    windows: HashMap<WindowId, ManagedWindow>,
    window_order: Vec<WindowId>,
    minimize_stack: Vec<WindowId>,
    exclusive_fullscreen_windows: HashSet<WindowId>,
    is_charging: bool,
    events: VecDeque<IpcEvent>,
    dispatched_execs: Vec<String>,
    dispatched_lua_callbacks: Vec<u32>,
    scratch_rects: Vec<(WindowId, PhysicalRect)>,
    scratch_batch: Vec<(WindowId, PhysicalRect)>,
    scratch_events: Vec<PlatformEvent>,
}

impl<B: PlatformBackend> CompositorEngine<B> {
    /// Initializes a new [`CompositorEngine`] from validated `hypr_config`, `shell_config`,
    /// and a [`PlatformBackend`].
    ///
    /// # Errors
    /// Returns [`CompositorError`] if `hypr_config` validation fails, window rules fail
    /// regex compilation, keybinds fail parsing, or monitor enumeration fails.
    pub fn new(
        hypr_config: HyprConfig,
        shell_config: ShellConfig,
        backend: B,
    ) -> Result<Self, CompositorError> {
        hypr_config.validate()?;
        let window_rules = compile_window_rules(&hypr_config.window_rules)?;
        let keybinds = compile_keybind_table(&hypr_config.keybinds)?;

        let connected = backend.enumerate_monitors()?;
        let monitors = resolve_monitors(&connected, &hypr_config.monitors);

        let mut workspaces = WorkspaceManager::new(
            hypr_config.dwindle.preserve_split,
            hypr_config.misc.hide_special_on_workspace_change,
        );
        for layout in &monitors {
            workspaces.ensure_monitor(layout.id, 1);
        }
        let active_monitor = monitors.first().map(|m| m.id);
        let idle_machine = IdleMachine::new(shell_config.idle_timeouts.clone());

        Ok(Self {
            hypr_config,
            shell_config,
            hypr_config_path: None,
            shell_config_path: None,
            window_rules,
            keybinds,
            workspaces,
            tiled_trees: HashMap::new(),
            idle_machine,
            shell_state: ShellState::new(),
            backend,
            monitors,
            active_monitor,
            focused_window: None,
            windows: HashMap::new(),
            window_order: Vec::new(),
            minimize_stack: Vec::new(),
            exclusive_fullscreen_windows: HashSet::new(),
            is_charging: false,
            events: VecDeque::new(),
            dispatched_execs: Vec::new(),
            dispatched_lua_callbacks: Vec::new(),
            scratch_rects: Vec::with_capacity(16),
            scratch_batch: Vec::with_capacity(16),
            scratch_events: Vec::with_capacity(16),
        })
    }

    /// Configures filesystem paths used when [`DispatchCommand::ReloadConfig`] is invoked.
    pub fn set_config_paths(&mut self, hypr_path: Option<PathBuf>, shell_path: Option<PathBuf>) {
        self.hypr_config_path = hypr_path;
        self.shell_config_path = shell_path;
    }

    /// Returns a shared reference to the underlying [`PlatformBackend`].
    pub const fn backend(&self) -> &B {
        &self.backend
    }

    /// Returns a mutable reference to the underlying [`PlatformBackend`].
    pub const fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Returns currently resolved monitor layouts.
    pub fn monitors(&self) -> &[MonitorLayout] {
        &self.monitors
    }

    /// Returns the currently active monitor identifier, if any.
    pub const fn active_monitor(&self) -> Option<MonitorId> {
        self.active_monitor
    }

    /// Returns the currently focused window identifier, if any.
    pub const fn focused_window(&self) -> Option<WindowId> {
        self.focused_window
    }

    /// Looks up tracked metadata for a managed window.
    pub fn window(&self, id: WindowId) -> Option<&ManagedWindow> {
        self.windows.get(&id)
    }

    /// Returns the total number of managed windows (including minimized/hidden windows).
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// Returns the hidden-window minimize stack (most recently minimized at the end).
    pub fn minimize_stack(&self) -> &[WindowId] {
        &self.minimize_stack
    }

    /// Returns `true` if `id` is currently hidden in the minimize stack.
    pub fn is_minimized(&self, id: WindowId) -> bool {
        self.minimize_stack.contains(&id)
    }

    /// Returns the current [`ShellState`].
    pub const fn shell_state(&self) -> &ShellState {
        &self.shell_state
    }

    /// Returns the active [`ShellConfig`].
    pub const fn shell_config(&self) -> &ShellConfig {
        &self.shell_config
    }

    /// Returns the active [`HyprConfig`].
    pub const fn hypr_config(&self) -> &HyprConfig {
        &self.hypr_config
    }

    /// Returns the underlying [`WorkspaceManager`].
    pub const fn workspaces(&self) -> &WorkspaceManager {
        &self.workspaces
    }

    /// Returns all pending buffered [`IpcEvent`]s without draining them.
    pub const fn queued_events(&self) -> &VecDeque<IpcEvent> {
        &self.events
    }

    /// Drains all buffered [`IpcEvent`]s into a `Vec`.
    pub fn drain_events(&mut self) -> Vec<IpcEvent> {
        self.events.drain(..).collect()
    }

    /// Drains all buffered [`IpcEvent`]s into `out`, reusing its allocation.
    pub fn drain_events_into(&mut self, out: &mut Vec<IpcEvent>) {
        out.clear();
        while let Some(ev) = self.events.pop_front() {
            out.push(ev);
        }
    }

    /// Drains any external commands triggered by [`CompiledAction::Exec`] bindings.
    pub fn drain_dispatched_execs(&mut self) -> Vec<String> {
        std::mem::take(&mut self.dispatched_execs)
    }

    /// Advances the edge-triggered [`IdleMachine`] using the compositor's tracked power state.
    pub fn step_idle(
        &mut self,
        idle_secs: u64,
        audio_active: bool,
        has_app_inhibitor: bool,
        out: &mut Vec<IdleAction>,
    ) {
        self.idle_machine.advance(
            idle_secs,
            self.is_charging,
            audio_active,
            has_app_inhibitor,
            out,
        );
    }

    /// Resets idle stage tracking on user activity, returning `Some(IdleAction::DpmsOn)`
    /// if DPMS was turned off.
    pub fn on_user_activity(&mut self) -> Option<IdleAction> {
        self.idle_machine.on_user_activity()
    }

    /// Polls pending events from [`PlatformBackend`] using a reusable scratch buffer
    /// and processes each event in order.
    ///
    /// # Errors
    /// Returns [`CompositorError`] if polling or processing any event fails.
    pub fn poll_and_process_events(&mut self) -> Result<usize, CompositorError> {
        self.scratch_events.clear();
        self.backend.poll_events(&mut self.scratch_events)?;
        let count = self.scratch_events.len();
        let mut idx = 0;
        while idx < count {
            // Take ownership via swap with a dummy event only after draining; here
            // cloning each event avoids reallocating `scratch_events` across calls.
            let ev = self.scratch_events[idx].clone();
            self.handle_platform_event(ev)?;
            idx += 1;
        }
        self.scratch_events.clear();
        Ok(count)
    }

    /// Processes a single [`PlatformEvent`].
    ///
    /// # Errors
    /// Returns [`CompositorError`] if layout application, rule evaluation, keybind parsing,
    /// or backend operations fail.
    pub fn handle_platform_event(&mut self, event: PlatformEvent) -> Result<(), CompositorError> {
        match event {
            PlatformEvent::WindowCreated(win) => self.on_window_created(win)?,
            PlatformEvent::WindowDestroyed(id) => self.on_window_destroyed(id)?,
            PlatformEvent::WindowFocused(id) => self.on_window_focused(id),
            PlatformEvent::WindowMoved(id, rect) => self.on_window_moved(id, rect),
            PlatformEvent::DisplayChanged => self.on_display_changed()?,
            PlatformEvent::PowerStateChanged { is_charging } => {
                self.is_charging = is_charging;
            }
            PlatformEvent::HotkeyTriggered(combo) => self.on_hotkey_triggered(&combo)?,
            PlatformEvent::ShutdownRequested => {
                self.backend.uncloak_all()?;
                self.minimize_stack.clear();
            }
        }
        Ok(())
    }

    /// Executes an [`IpcRequest`] synchronously, returning an [`IpcResponse`] and buffering
    /// any resulting [`IpcEvent`]s.
    ///
    /// # Errors
    /// Returns [`CompositorError`] on backend or configuration reload failures.
    pub fn handle_ipc_request(&mut self, req: IpcRequest) -> Result<IpcResponse, CompositorError> {
        match req {
            IpcRequest::Ping => Ok(IpcResponse::Ack("pong".to_string())),
            IpcRequest::QueryMonitors => Ok(self.query_monitors_response()),
            IpcRequest::QueryWorkspaces => Ok(self.query_workspaces_response()),
            IpcRequest::ToggleDrawer(target) => {
                let open = self.shell_state.toggle_drawer(target);
                self.events.push_back(IpcEvent::DrawerToggled {
                    drawer: target,
                    open,
                });
                Ok(IpcResponse::Ack(format!("drawer {target:?} open={open}")))
            }
            IpcRequest::OpenNexus => {
                if !self.shell_state.is_drawer_open(DrawerTarget::Nexus) {
                    self.shell_state.toggle_drawer(DrawerTarget::Nexus);
                }
                self.events.push_back(IpcEvent::DrawerToggled {
                    drawer: DrawerTarget::Nexus,
                    open: true,
                });
                Ok(IpcResponse::Ack("nexus opened".to_string()))
            }
            IpcRequest::OpenClipPicker => {
                if !self.shell_state.is_drawer_open(DrawerTarget::Picker) {
                    self.shell_state.toggle_drawer(DrawerTarget::Picker);
                }
                self.events.push_back(IpcEvent::DrawerToggled {
                    drawer: DrawerTarget::Picker,
                    open: true,
                });
                Ok(IpcResponse::Ack("clip picker opened".to_string()))
            }
            IpcRequest::AdjustBrightness { delta_percent } => Ok(IpcResponse::Ack(format!(
                "brightness adjusted by {delta_percent}%"
            ))),
            IpcRequest::ShellLifecycle(cmd) => Ok(IpcResponse::Ack(format!(
                "shell lifecycle {cmd:?} (explorer_replaced={})",
                self.backend.is_explorer_shell_replaced()
            ))),
            IpcRequest::Dispatch(cmd) => self.handle_dispatch(cmd),
        }
    }

    /// Atomically swaps `HyprConfig` and `ShellConfig` (recompiling window rules, keybinds,
    /// idle rules, and monitor rules) while preserving all existing managed windows and
    /// workspace assignments.
    ///
    /// # Errors
    /// Returns [`CompositorError`] if the new config fails validation or compilation, leaving
    /// existing runtime state untouched.
    pub fn reload_config(
        &mut self,
        new_hypr: HyprConfig,
        new_shell: ShellConfig,
    ) -> Result<(), CompositorError> {
        new_hypr.validate()?;
        let new_rules = compile_window_rules(&new_hypr.window_rules)?;
        let new_keybinds = compile_keybind_table(&new_hypr.keybinds)?;

        let connected = self.backend.enumerate_monitors()?;
        let new_monitors = resolve_monitors(&connected, &new_hypr.monitors);
        let new_idle = IdleMachine::new(new_shell.idle_timeouts.clone());

        self.hypr_config = new_hypr;
        self.shell_config = new_shell;
        self.window_rules = new_rules;
        self.keybinds = new_keybinds;
        self.idle_machine = new_idle;
        self.monitors = new_monitors;

        for layout in &self.monitors {
            self.workspaces.ensure_monitor(layout.id, 1);
        }
        if self
            .active_monitor
            .is_some_and(|id| !self.monitors.iter().any(|m| m.id == id))
        {
            self.active_monitor = self.monitors.first().map(|m| m.id);
        }

        self.apply_visible_layouts()?;
        self.events.push_back(IpcEvent::ConfigReloaded);
        Ok(())
    }

    fn on_window_created(&mut self, win: PlatformWindow) -> Result<(), CompositorError> {
        if !is_manageable_window(&win) {
            return Ok(());
        }
        if self.windows.contains_key(&win.id) {
            return Ok(());
        }
        let Some(monitor) = self.active_monitor_layout().cloned() else {
            return Ok(());
        };
        let ws_num = self.workspaces.active_workspace(monitor.id);
        let ws = WorkspaceId::Numbered(ws_num);

        let evaluated = self.evaluate_rules_fixed_point(&win);
        let is_floating = evaluated.float.unwrap_or(false);
        let is_pinned = evaluated.pin.unwrap_or(false);
        let is_fullscreen = win.is_exclusive_fullscreen;
        if win.is_exclusive_fullscreen {
            self.exclusive_fullscreen_windows.insert(win.id);
        }

        let mut floating_rect = win.outer_rect.inset(win.frame_insets);
        if is_floating {
            floating_rect = compute_floating_rect(
                monitor.bounds,
                floating_rect,
                evaluated.size.as_ref(),
                evaluated.move_pos.as_ref(),
                evaluated.center,
            )?;
            self.workspaces
                .add_floating_window(ws.clone(), win.id, floating_rect);
        } else {
            let target = self.tiled_insertion_target(&ws);
            self.insert_tiled_into_workspace(&ws, win.id, target, monitor.bounds);
        }
        if is_fullscreen {
            self.workspaces.set_fullscreen(win.id, true);
        }

        let managed = ManagedWindow {
            id: win.id,
            pid: win.pid,
            frame_insets: win.frame_insets,
            is_floating,
            is_pinned,
            is_fullscreen,
            assigned_workspace: ws,
            monitor_id: monitor.id,
            title: win.title,
            class_name: win.class_name,
            process_name: win.process_name,
            floating_rect,
        };
        self.window_order.push(managed.id);
        let title_for_event = managed.title.clone();
        self.windows.insert(managed.id, managed);

        if self.hypr_config.misc.focus_on_activate || self.focused_window.is_none() {
            self.focused_window = Some(win.id);
            self.events.push_back(IpcEvent::ActiveWindowChanged {
                window: Some(win.id),
                title: title_for_event,
            });
        }

        self.apply_visible_layouts()
    }

    fn evaluate_rules_fixed_point(
        &self,
        win: &PlatformWindow,
    ) -> hyprwin_core::EvaluatedWindowRule {
        let mut evaluated = self.window_rules.evaluate(&WindowQuery {
            class: &win.class_name,
            title: &win.title,
            process: &win.process_name,
            is_pinned: false,
            is_floating: false,
        });
        let pin = evaluated.pin.unwrap_or(false);
        let float = evaluated.float.unwrap_or(false);
        if pin || float {
            evaluated = self.window_rules.evaluate(&WindowQuery {
                class: &win.class_name,
                title: &win.title,
                process: &win.process_name,
                is_pinned: pin,
                is_floating: float,
            });
        }
        evaluated
    }

    fn on_window_destroyed(&mut self, id: WindowId) -> Result<(), CompositorError> {
        let Some(removed) = self.windows.remove(&id) else {
            return Ok(());
        };
        self.window_order.retain(|&w| w != id);
        self.minimize_stack.retain(|&w| w != id);
        self.exclusive_fullscreen_windows.remove(&id);
        self.remove_from_workspace_and_tree(&removed.assigned_workspace, id);

        match self.backend.set_window_cloaked(id, removed.pid, false) {
            Ok(()) | Err(PlatformError::WindowNotFound(_) | PlatformError::AccessDenied(_)) => {}
            Err(err) => return Err(err.into()),
        }

        if self.focused_window == Some(id) {
            self.focused_window = self.first_visible_window_on_active_monitor();
            let title = self
                .focused_window
                .and_then(|fid| self.windows.get(&fid))
                .map_or_else(String::new, |w| w.title.clone());
            self.events.push_back(IpcEvent::ActiveWindowChanged {
                window: self.focused_window,
                title,
            });
        }

        self.apply_visible_layouts()
    }

    fn on_window_focused(&mut self, id: WindowId) {
        let Some(win) = self.windows.get(&id) else {
            return;
        };
        self.focused_window = Some(id);
        let mon_for_ws = self.monitors.iter().find_map(|m| {
            let active_num = WorkspaceId::Numbered(self.workspaces.active_workspace(m.id));
            let active_spec = self
                .workspaces
                .active_special(m.id)
                .map(|s| WorkspaceId::Special(s.to_string()));
            (win.assigned_workspace == active_num
                || active_spec.as_ref() == Some(&win.assigned_workspace))
            .then_some(m.id)
        });
        if let Some(m_id) = mon_for_ws {
            self.active_monitor = Some(m_id);
        }
        self.events.push_back(IpcEvent::ActiveWindowChanged {
            window: Some(id),
            title: win.title.clone(),
        });
    }

    fn on_window_moved(&mut self, id: WindowId, rect: PhysicalRect) {
        let Some(win) = self.windows.get_mut(&id) else {
            return;
        };
        if win.is_floating {
            let visual = rect.inset(win.frame_insets);
            win.floating_rect = visual;
            self.workspaces
                .add_floating_window(win.assigned_workspace.clone(), id, visual);
        }
    }

    fn on_display_changed(&mut self) -> Result<(), CompositorError> {
        let connected = self.backend.enumerate_monitors()?;
        self.monitors = resolve_monitors(&connected, &self.hypr_config.monitors);
        for layout in &self.monitors {
            self.workspaces.ensure_monitor(layout.id, 1);
        }
        if self
            .active_monitor
            .is_some_and(|id| !self.monitors.iter().any(|m| m.id == id))
        {
            self.active_monitor = self.monitors.first().map(|m| m.id);
        }
        self.sync_workspace_cloaking()?;
        self.apply_visible_layouts()?;
        self.events.push_back(IpcEvent::MonitorChanged);
        Ok(())
    }

    fn on_hotkey_triggered(&mut self, combo_str: &str) -> Result<(), CompositorError> {
        let combo = KeybindCombo::parse(combo_str)?;
        let Some(entry) = self.keybinds.lookup(combo.mods, combo.key, false) else {
            return Ok(());
        };
        match entry.action.clone() {
            CompiledAction::ShellIpc(req) => {
                let _ = self.handle_ipc_request(req)?;
            }
            CompiledAction::InternalDispatch(cmd) => {
                let _ = self.handle_ipc_request(IpcRequest::Dispatch(cmd))?;
            }
            CompiledAction::Exec(cmd) => {
                self.dispatched_execs.push(cmd);
            }
            CompiledAction::LuaCallback(id) => {
                self.dispatched_lua_callbacks.push(id);
            }
        }
        Ok(())
    }

    fn handle_dispatch(&mut self, cmd: DispatchCommand) -> Result<IpcResponse, CompositorError> {
        match cmd {
            DispatchCommand::FocusWorkspace(ws) => self.dispatch_focus_workspace(ws),
            DispatchCommand::ToggleSpecialWorkspace(name) => self.dispatch_toggle_special(&name),
            DispatchCommand::ToggleSplit => self.dispatch_toggle_split(),
            DispatchCommand::ToggleFullscreen => self.dispatch_toggle_fullscreen(),
            DispatchCommand::ToggleFloating => self.dispatch_toggle_floating(),
            DispatchCommand::CycleNextWindow => Ok(self.dispatch_cycle_next_window()),
            DispatchCommand::MinimizeToggle => self.dispatch_minimize_toggle(),
            DispatchCommand::ReloadConfig => self.dispatch_reload_config(),
        }
    }

    fn dispatch_focus_workspace(&mut self, ws: u8) -> Result<IpcResponse, CompositorError> {
        if ws == 0 {
            return Ok(IpcResponse::Error(
                "workspace number must be >= 1".to_string(),
            ));
        }
        let Some(mon_id) = self.active_monitor_id() else {
            return Ok(IpcResponse::Error("no active monitor".to_string()));
        };

        self.workspaces.switch_monitor_workspace(mon_id, ws);
        self.sync_workspace_cloaking()?;
        self.refresh_focus_for_monitor(mon_id);
        self.apply_visible_layouts()?;
        self.events.push_back(IpcEvent::WorkspaceChanged {
            monitor: mon_id,
            workspace: ws,
        });
        Ok(IpcResponse::Ack(format!("focused workspace {ws}")))
    }

    fn dispatch_toggle_special(&mut self, name: &str) -> Result<IpcResponse, CompositorError> {
        let Some(mon_id) = self.active_monitor_id() else {
            return Ok(IpcResponse::Error("no active monitor".to_string()));
        };
        self.workspaces.toggle_special(mon_id, name);
        self.sync_workspace_cloaking()?;
        self.apply_visible_layouts()?;
        let active = self.workspaces.active_special(mon_id).is_some();
        Ok(IpcResponse::Ack(format!(
            "special workspace `{name}` active={active}"
        )))
    }

    fn dispatch_toggle_split(&mut self) -> Result<IpcResponse, CompositorError> {
        let Some(win_id) = self.focused_window else {
            return Ok(IpcResponse::Ack("no focused window".to_string()));
        };
        let Some(win) = self.windows.get(&win_id) else {
            return Ok(IpcResponse::Ack("no focused window".to_string()));
        };
        if win.is_floating || win.is_fullscreen {
            return Ok(IpcResponse::Ack(
                "focused window is not tiled; split unchanged".to_string(),
            ));
        }
        let toggled = self
            .tiled_trees
            .get_mut(&win.assigned_workspace)
            .is_some_and(|tree| tree.toggle_split(win_id));
        if toggled {
            self.apply_visible_layouts()?;
        }
        Ok(IpcResponse::Ack(format!("togglesplit={toggled}")))
    }

    fn dispatch_toggle_fullscreen(&mut self) -> Result<IpcResponse, CompositorError> {
        let Some(win_id) = self.focused_window else {
            return Ok(IpcResponse::Ack("no focused window".to_string()));
        };
        let Some(win) = self.windows.get_mut(&win_id) else {
            return Ok(IpcResponse::Ack("no focused window".to_string()));
        };
        win.is_fullscreen = !win.is_fullscreen;
        let enabled = win.is_fullscreen;
        self.workspaces.set_fullscreen(win_id, enabled);
        self.apply_visible_layouts()?;
        Ok(IpcResponse::Ack(format!("fullscreen={enabled}")))
    }

    fn dispatch_toggle_floating(&mut self) -> Result<IpcResponse, CompositorError> {
        let Some(win_id) = self.focused_window else {
            return Ok(IpcResponse::Ack("no focused window".to_string()));
        };
        let Some(win) = self.windows.get(&win_id).cloned() else {
            return Ok(IpcResponse::Ack("no focused window".to_string()));
        };
        let mon_bounds = self
            .monitor_bounds_for(win.monitor_id)
            .unwrap_or_else(|| PhysicalRect::new(0, 0, 1920, 1080));

        if win.is_floating {
            self.workspaces.remove_window(win_id);
            self.insert_tiled_into_workspace(&win.assigned_workspace, win_id, None, mon_bounds);
            if let Some(entry) = self.windows.get_mut(&win_id) {
                entry.is_floating = false;
            }
        } else {
            self.remove_from_workspace_and_tree(&win.assigned_workspace, win_id);
            let rect = if win.floating_rect.is_empty() {
                centered_fallback_rect(mon_bounds)
            } else {
                win.floating_rect
            };
            self.workspaces
                .add_floating_window(win.assigned_workspace.clone(), win_id, rect);
            if let Some(entry) = self.windows.get_mut(&win_id) {
                entry.is_floating = true;
                entry.floating_rect = rect;
            }
        }

        self.apply_visible_layouts()?;
        let now_floating = self.windows.get(&win_id).is_some_and(|w| w.is_floating);
        Ok(IpcResponse::Ack(format!("floating={now_floating}")))
    }

    fn dispatch_cycle_next_window(&mut self) -> IpcResponse {
        let Some(mon_id) = self.active_monitor_id() else {
            return IpcResponse::Error("no active monitor".to_string());
        };
        let visible_candidates = self.visible_windows_on_monitor(mon_id);
        if visible_candidates.is_empty() {
            return IpcResponse::Ack("no windows to cycle".to_string());
        }
        let next_idx = self
            .focused_window
            .and_then(|cur| visible_candidates.iter().position(|&id| id == cur))
            .map_or(0, |idx| (idx + 1) % visible_candidates.len());

        let next_id = visible_candidates[next_idx];
        self.focused_window = Some(next_id);
        let title = self
            .windows
            .get(&next_id)
            .map_or_else(String::new, |w| w.title.clone());
        self.events.push_back(IpcEvent::ActiveWindowChanged {
            window: Some(next_id),
            title,
        });
        IpcResponse::Ack(format!("focused window {}", next_id.0))
    }

    fn dispatch_minimize_toggle(&mut self) -> Result<IpcResponse, CompositorError> {
        if let Some(win_id) = self.focused_window
            && self.windows.contains_key(&win_id)
            && !self.is_minimized(win_id)
        {
            return self.minimize_window(win_id);
        }
        self.restore_top_minimized_window()
    }

    fn minimize_window(&mut self, win_id: WindowId) -> Result<IpcResponse, CompositorError> {
        let Some(win) = self.windows.get(&win_id).cloned() else {
            return Ok(IpcResponse::Ack("no window to minimize".to_string()));
        };
        self.set_window_cloaked_resilient(win_id, win.pid, true)?;
        self.minimize_stack.push(win_id);
        self.remove_from_workspace_and_tree(&win.assigned_workspace, win_id);

        self.focused_window = self.first_visible_window_on_active_monitor();
        let title = self
            .focused_window
            .and_then(|fid| self.windows.get(&fid))
            .map_or_else(String::new, |w| w.title.clone());
        self.events.push_back(IpcEvent::ActiveWindowChanged {
            window: self.focused_window,
            title,
        });
        self.apply_visible_layouts()?;
        Ok(IpcResponse::Ack(format!("minimized window {}", win_id.0)))
    }

    fn restore_top_minimized_window(&mut self) -> Result<IpcResponse, CompositorError> {
        let active_ws = self
            .active_monitor_id()
            .map(|m| WorkspaceId::Numbered(self.workspaces.active_workspace(m)));

        let stack_pos = active_ws
            .as_ref()
            .and_then(|ws| {
                self.minimize_stack.iter().rposition(|id| {
                    self.windows
                        .get(id)
                        .is_some_and(|w| &w.assigned_workspace == ws)
                })
            })
            .or_else(|| (!self.minimize_stack.is_empty()).then_some(self.minimize_stack.len() - 1));

        let Some(idx) = stack_pos else {
            return Ok(IpcResponse::Ack("minimize stack empty".to_string()));
        };

        let win_id = self.minimize_stack.remove(idx);
        let Some(win) = self.windows.get(&win_id).cloned() else {
            return Ok(IpcResponse::Ack("no minimized window".to_string()));
        };

        let target_ws = active_ws.unwrap_or_else(|| win.assigned_workspace.clone());
        let mon_id = self.active_monitor_id().unwrap_or(win.monitor_id);
        let mon_bounds = self
            .monitor_bounds_for(mon_id)
            .unwrap_or_else(|| PhysicalRect::new(0, 0, 1920, 1080));

        if let Some(entry) = self.windows.get_mut(&win_id) {
            entry.assigned_workspace = target_ws.clone();
            entry.monitor_id = mon_id;
        }

        if win.is_floating {
            self.workspaces
                .add_floating_window(target_ws, win_id, win.floating_rect);
        } else {
            let target = self.tiled_insertion_target(&target_ws);
            self.insert_tiled_into_workspace(&target_ws, win_id, target, mon_bounds);
        }
        if win.is_fullscreen {
            self.workspaces.set_fullscreen(win_id, true);
        }

        self.set_window_cloaked_resilient(win_id, win.pid, false)?;
        self.focused_window = Some(win_id);
        self.events.push_back(IpcEvent::ActiveWindowChanged {
            window: Some(win_id),
            title: win.title,
        });
        self.apply_visible_layouts()?;
        Ok(IpcResponse::Ack(format!("restored window {}", win_id.0)))
    }

    fn dispatch_reload_config(&mut self) -> Result<IpcResponse, CompositorError> {
        let loader = ConfigLoader::new();
        let new_hypr = if let Some(path) = &self.hypr_config_path {
            loader.load_from_file(path)?
        } else {
            let default_path = std::path::Path::new("configs/base/hyprland.lua");
            loader.load_or_defaults(default_path.exists().then_some(default_path))?
        };
        let new_shell = if let Some(path) = &self.shell_config_path {
            let raw = std::fs::read_to_string(path).map_err(ConfigLoadError::from)?;
            ShellConfig::from_caelestia_json(&raw)?
        } else {
            let default_shell = std::path::Path::new("configs/base/shell.json");
            if default_shell.exists() {
                let raw = std::fs::read_to_string(default_shell).map_err(ConfigLoadError::from)?;
                ShellConfig::from_caelestia_json(&raw)?
            } else {
                self.shell_config.clone()
            }
        };
        self.reload_config(new_hypr, new_shell)?;
        Ok(IpcResponse::Ack("config reloaded".to_string()))
    }

    fn query_monitors_response(&self) -> IpcResponse {
        let summaries = self
            .monitors
            .iter()
            .map(|m| MonitorSummary {
                id: m.id,
                name: m.name.clone(),
                active_workspace: self.workspaces.active_workspace(m.id),
            })
            .collect();
        IpcResponse::Monitors(summaries)
    }

    fn query_workspaces_response(&self) -> IpcResponse {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for mon in &self.monitors {
            let ws = self.workspaces.active_workspace(mon.id);
            counts.entry(ws.to_string()).or_insert(0);
            if let Some(sp) = self.workspaces.active_special(mon.id) {
                counts.entry(format!("special:{sp}")).or_insert(0);
            }
        }
        for win in self.windows.values() {
            let label = format_workspace_id(&win.assigned_workspace);
            *counts.entry(label).or_insert(0) += 1;
        }
        let mut summaries: Vec<WorkspaceSummary> = counts
            .into_iter()
            .map(|(workspace_id, window_count)| WorkspaceSummary {
                workspace_id,
                window_count,
            })
            .collect();
        summaries.sort_by(|a, b| a.workspace_id.cmp(&b.workspace_id));
        IpcResponse::Workspaces(summaries)
    }

    fn sync_workspace_cloaking(&mut self) -> Result<(), CompositorError> {
        let windows_snapshot: Vec<(WindowId, u32, bool, WorkspaceId)> = self
            .windows
            .values()
            .map(|w| (w.id, w.pid, w.is_pinned, w.assigned_workspace.clone()))
            .collect();

        for (id, pid, is_pinned, assigned_ws) in windows_snapshot {
            if self.is_minimized(id) {
                continue;
            }
            if is_pinned {
                self.set_window_cloaked_resilient(id, pid, false)?;
                continue;
            }
            let visible = self.is_workspace_visible(&assigned_ws);
            self.set_window_cloaked_resilient(id, pid, !visible)?;
        }
        Ok(())
    }

    fn set_window_cloaked_resilient(
        &mut self,
        id: WindowId,
        pid: u32,
        cloaked: bool,
    ) -> Result<(), CompositorError> {
        match self.backend.set_window_cloaked(id, pid, cloaked) {
            Ok(()) => Ok(()),
            Err(PlatformError::AccessDenied(_)) => {
                self.events.push_back(IpcEvent::ErrorToast {
                    title: "UIPI Access Denied".to_string(),
                    detail: format!("cannot cloak/uncloak elevated window {}", id.0),
                });
                Ok(())
            }
            Err(err) => Err(err.into()),
        }
    }

    fn apply_visible_layouts(&mut self) -> Result<(), CompositorError> {
        self.scratch_batch.clear();
        let gaps_in = self.hypr_config.general.gaps_in;

        for mon_idx in 0..self.monitors.len() {
            let mon = self.monitors[mon_idx].clone();
            let active_num = WorkspaceId::Numbered(self.workspaces.active_workspace(mon.id));
            self.append_workspace_placements(&active_num, mon.bounds, gaps_in);

            if let Some(sp) = self.workspaces.active_special(mon.id) {
                let sp_ws = WorkspaceId::Special(sp.to_string());
                self.append_workspace_placements(&sp_ws, mon.bounds, gaps_in);
            }

            // Keep pinned floating windows positioned on their owning monitor across workspace changes.
            for idx in 0..self.window_order.len() {
                let id = self.window_order[idx];
                let Some(win) = self.windows.get(&id) else {
                    continue;
                };
                if !win.is_pinned
                    || win.monitor_id != mon.id
                    || self.is_minimized(id)
                    || self.exclusive_fullscreen_windows.contains(&id)
                    || self
                        .scratch_batch
                        .iter()
                        .any(|&(placed_id, _)| placed_id == id)
                {
                    continue;
                }
                let expanded = win.floating_rect.expand(win.frame_insets);
                self.scratch_batch.push((id, expanded));
            }
        }

        if self.scratch_batch.is_empty() {
            return Ok(());
        }

        loop {
            match self.backend.apply_window_rects(&self.scratch_batch) {
                Ok(()) => return Ok(()),
                Err(PlatformError::AccessDenied(bad_id)) => {
                    self.events.push_back(IpcEvent::ErrorToast {
                        title: "UIPI Access Denied".to_string(),
                        detail: format!("skipped elevated window {}", bad_id.0),
                    });
                    let before = self.scratch_batch.len();
                    self.scratch_batch.retain(|&(id, _)| id != bad_id);
                    if self.scratch_batch.is_empty() || self.scratch_batch.len() == before {
                        return Ok(());
                    }
                }
                Err(err) => return Err(err.into()),
            }
        }
    }

    fn append_workspace_placements(
        &mut self,
        ws: &WorkspaceId,
        work_area: PhysicalRect,
        gaps_in: u32,
    ) {
        self.scratch_rects.clear();

        if let Some(fs_id) = self.fullscreen_window_on_workspace(ws) {
            if !self.exclusive_fullscreen_windows.contains(&fs_id) {
                let insets = self
                    .windows
                    .get(&fs_id)
                    .map_or_else(Insets::default, |w| w.frame_insets);
                self.scratch_batch.push((fs_id, work_area.expand(insets)));
            }
            return;
        }

        if let Some(tree) = self.tiled_trees.get(ws) {
            let gaps_out = self.gaps_out_for_workspace(ws);
            tree.compute_layout_into(work_area, gaps_in, gaps_out, &mut self.scratch_rects);
        }

        for idx in 0..self.window_order.len() {
            let id = self.window_order[idx];
            if let Some(win) = self.windows.get(&id)
                && &win.assigned_workspace == ws
                && win.is_floating
                && !self.is_minimized(id)
            {
                self.scratch_rects.push((id, win.floating_rect));
            }
        }

        for &(id, rect) in &self.scratch_rects {
            if self.exclusive_fullscreen_windows.contains(&id) {
                continue;
            }
            let insets = self
                .windows
                .get(&id)
                .map_or_else(Insets::default, |w| w.frame_insets);
            self.scratch_batch.push((id, rect.expand(insets)));
        }
    }

    fn fullscreen_window_on_workspace(&self, ws: &WorkspaceId) -> Option<WindowId> {
        self.window_order.iter().copied().find(|id| {
            self.windows.get(id).is_some_and(|w| {
                &w.assigned_workspace == ws && w.is_fullscreen && !self.is_minimized(*id)
            })
        })
    }

    fn gaps_out_for_workspace(&self, ws: &WorkspaceId) -> u32 {
        let label = format_workspace_id(ws);
        self.hypr_config
            .workspace_rules
            .iter()
            .find(|r| r.workspace == label)
            .and_then(|r| r.gaps_out)
            .unwrap_or(self.hypr_config.general.gaps_out)
    }

    fn insert_tiled_into_workspace(
        &mut self,
        ws: &WorkspaceId,
        id: WindowId,
        target: Option<WindowId>,
        hint_rect: PhysicalRect,
    ) {
        self.workspaces
            .add_tiled_window(ws.clone(), id, target, hint_rect);
        let preserve = self.hypr_config.dwindle.preserve_split;
        self.tiled_trees
            .entry(ws.clone())
            .or_insert_with(|| DwindleTree::new(preserve))
            .insert(id, target, hint_rect);
    }

    fn remove_from_workspace_and_tree(&mut self, ws: &WorkspaceId, id: WindowId) {
        self.workspaces.remove_window(id);
        if let Some(tree) = self.tiled_trees.get_mut(ws) {
            tree.remove(id);
        }
    }

    fn tiled_insertion_target(&self, ws: &WorkspaceId) -> Option<WindowId> {
        self.focused_window.filter(|fid| {
            self.windows.get(fid).is_some_and(|w| {
                &w.assigned_workspace == ws && !w.is_floating && !self.is_minimized(*fid)
            })
        })
    }

    fn active_monitor_id(&self) -> Option<MonitorId> {
        self.active_monitor
            .or_else(|| self.monitors.first().map(|m| m.id))
    }

    fn active_monitor_layout(&self) -> Option<&MonitorLayout> {
        let target = self.active_monitor_id()?;
        self.monitors.iter().find(|m| m.id == target)
    }

    fn monitor_bounds_for(&self, monitor: MonitorId) -> Option<PhysicalRect> {
        self.monitors
            .iter()
            .find(|m| m.id == monitor)
            .map(|m| m.bounds)
    }

    fn is_workspace_visible(&self, ws: &WorkspaceId) -> bool {
        self.monitors.iter().any(|m| {
            let active_num = WorkspaceId::Numbered(self.workspaces.active_workspace(m.id));
            let active_sp = self
                .workspaces
                .active_special(m.id)
                .map(|s| WorkspaceId::Special(s.to_string()));
            ws == &active_num || active_sp.as_ref() == Some(ws)
        })
    }

    fn visible_windows_on_monitor(&self, mon_id: MonitorId) -> Vec<WindowId> {
        let active_num = WorkspaceId::Numbered(self.workspaces.active_workspace(mon_id));
        let active_sp = self
            .workspaces
            .active_special(mon_id)
            .map(|s| WorkspaceId::Special(s.to_string()));

        self.window_order
            .iter()
            .copied()
            .filter(|id| {
                !self.is_minimized(*id)
                    && self.windows.get(id).is_some_and(|w| {
                        w.assigned_workspace == active_num
                            || active_sp.as_ref() == Some(&w.assigned_workspace)
                            || (w.is_pinned && w.monitor_id == mon_id)
                    })
            })
            .collect()
    }

    fn first_visible_window_on_active_monitor(&self) -> Option<WindowId> {
        let mon_id = self.active_monitor_id()?;
        self.visible_windows_on_monitor(mon_id).into_iter().next()
    }

    fn refresh_focus_for_monitor(&mut self, mon_id: MonitorId) {
        let still_visible = self.focused_window.is_some_and(|fid| {
            !self.is_minimized(fid)
                && self.windows.get(&fid).is_some_and(|w| {
                    w.is_pinned || self.is_workspace_visible(&w.assigned_workspace)
                })
        });
        if still_visible {
            return;
        }
        let next = self.visible_windows_on_monitor(mon_id).into_iter().next();
        if next != self.focused_window {
            self.focused_window = next;
            let title = next
                .and_then(|fid| self.windows.get(&fid))
                .map_or_else(String::new, |w| w.title.clone());
            self.events.push_back(IpcEvent::ActiveWindowChanged {
                window: next,
                title,
            });
        }
    }
}

fn format_workspace_id(ws: &WorkspaceId) -> String {
    match ws {
        WorkspaceId::Numbered(n) => n.to_string(),
        WorkspaceId::Special(name) => format!("special:{name}"),
    }
}

fn compute_floating_rect(
    monitor_bounds: PhysicalRect,
    initial_rect: PhysicalRect,
    size_expr: Option<&(String, String)>,
    move_expr: Option<&(String, String)>,
    center: Option<bool>,
) -> Result<PhysicalRect, CompositorError> {
    let mut rect = initial_rect;
    let mut vars = GeomVars::from_rects(monitor_bounds, rect);

    if let Some((w_expr, h_expr)) = size_expr {
        let w = eval_geom_expr(w_expr, vars)?;
        let h = eval_geom_expr(h_expr, vars)?;
        rect.width = u32::try_from(w.max(1)).unwrap_or(1);
        rect.height = u32::try_from(h.max(1)).unwrap_or(1);
        vars = GeomVars::from_rects(monitor_bounds, rect);
    }

    if let Some((x_expr, y_expr)) = move_expr {
        let dx = eval_geom_expr(x_expr, vars)?;
        let dy = eval_geom_expr(y_expr, vars)?;
        rect.x = monitor_bounds.x.saturating_add(dx);
        rect.y = monitor_bounds.y.saturating_add(dy);
    } else if center == Some(true) {
        let offset_x =
            i32::try_from(monitor_bounds.width.saturating_sub(rect.width) / 2).unwrap_or(i32::MAX);
        let offset_y = i32::try_from(monitor_bounds.height.saturating_sub(rect.height) / 2)
            .unwrap_or(i32::MAX);
        rect.x = monitor_bounds.x.saturating_add(offset_x);
        rect.y = monitor_bounds.y.saturating_add(offset_y);
    }

    Ok(rect)
}

fn centered_fallback_rect(bounds: PhysicalRect) -> PhysicalRect {
    let width = (bounds.width / 2).max(320);
    let height = (bounds.height / 2).max(240);
    let offset_x = i32::try_from(bounds.width.saturating_sub(width) / 2).unwrap_or(0);
    let offset_y = i32::try_from(bounds.height.saturating_sub(height) / 2).unwrap_or(0);
    PhysicalRect::new(
        bounds.x.saturating_add(offset_x),
        bounds.y.saturating_add(offset_y),
        width,
        height,
    )
}

fn compile_window_rules(specs: &[WindowRuleSpec]) -> Result<WindowRuleEngine, WindowRuleError> {
    let inputs: Vec<WindowRuleInput> = specs
        .iter()
        .map(|s| WindowRuleInput {
            class: s.match_class.clone(),
            title: s.match_title.clone(),
            process: s.match_process.clone(),
            match_pin: s.match_pin,
            match_float: s.match_float,
            pin: s.pin,
            float: s.float,
            size: s.size.clone(),
            move_pos: s.move_pos.clone(),
            border_color: s.border_color.clone(),
            center: s.center,
            keep_aspect_ratio: s.keep_aspect_ratio,
            immediate: s.immediate,
            no_shadow: s.no_shadow,
            no_blur: s.no_blur,
        })
        .collect();
    WindowRuleEngine::compile(&inputs)
}

fn compile_keybind_table(
    specs: &[KeybindSpec],
) -> Result<KeybindTable<CompiledAction>, KeybindParseError> {
    let mut entries = Vec::with_capacity(specs.len());
    for spec in specs {
        let combo = KeybindCombo::parse(&spec.combo)?;
        entries.push(KeybindEntry {
            combo,
            action: spec.compiled.clone(),
            release: spec.release,
            locked: spec.locked,
            repeating: spec.repeating,
        });
    }
    Ok(KeybindTable::new(entries))
}

#[cfg(test)]
mod tests {
    use hyprwin_win32::MockBackend;

    use super::*;

    fn make_window(id: u64, title: &str, class_name: &str, process: &str) -> PlatformWindow {
        PlatformWindow {
            id: WindowId(id),
            pid: 1000 + u32::try_from(id).unwrap_or(0),
            class_name: class_name.to_string(),
            title: title.to_string(),
            process_name: process.to_string(),
            outer_rect: PhysicalRect::new(100, 100, 800, 600),
            frame_insets: Insets::new(0, 7, 7, 7),
            is_elevated: false,
            is_exclusive_fullscreen: false,
            is_cloaked_by_shell: false,
            is_tool_window: false,
            is_hung: false,
        }
    }

    #[test]
    fn filters_unmanageable_windows_and_applies_frame_insets_on_tiling()
    -> Result<(), CompositorError> {
        let hypr = HyprConfig::base_setup_defaults();
        let shell = ShellConfig::caelestia_defaults();
        let mut engine = CompositorEngine::new(hypr, shell, MockBackend::with_default_monitors())?;

        // UWP ghost frame should be ignored
        let mut ghost = make_window(
            1,
            "Settings",
            "ApplicationFrameWindow",
            "ApplicationFrameHost.exe",
        );
        ghost.is_cloaked_by_shell = true;
        engine.handle_platform_event(PlatformEvent::WindowCreated(ghost))?;
        assert_eq!(engine.window_count(), 0);

        // Two normal tiled windows on 1920x1200 primary monitor (gaps_out=5, gaps_in=4)
        engine.handle_platform_event(PlatformEvent::WindowCreated(make_window(
            10,
            "WezTerm",
            "org.wezfurlong.wezterm",
            "wezterm-gui.exe",
        )))?;
        engine.handle_platform_event(PlatformEvent::WindowCreated(make_window(
            11,
            "Neovim",
            "org.wezfurlong.wezterm",
            "wezterm-gui.exe",
        )))?;
        assert_eq!(engine.window_count(), 2);

        // Expected Dwindle visual rects on 1920x1200:
        // inner = (5, 5, 1910, 1190) -> usable = 1910 - 4 = 1906 -> left=953, right=953
        // expanded by Win11 frame insets (top=0, right=7, bottom=7, left=7):
        assert_eq!(
            engine.backend().rects.get(&WindowId(10)),
            Some(&PhysicalRect::new(5 - 7, 5, 953 + 14, 1190 + 7))
        );
        assert_eq!(
            engine.backend().rects.get(&WindowId(11)),
            Some(&PhysicalRect::new(5 + 953 + 4 - 7, 5, 953 + 14, 1190 + 7))
        );

        // Toggle split flips horizontal split to vertical
        let resp = engine.handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::ToggleSplit))?;
        assert_eq!(resp, IpcResponse::Ack("togglesplit=true".to_string()));
        let r10 =
            engine
                .backend()
                .rects
                .get(&WindowId(10))
                .copied()
                .ok_or(CompositorError::Platform(PlatformError::WindowNotFound(
                    WindowId(10),
                )))?;
        let r11 =
            engine
                .backend()
                .rects
                .get(&WindowId(11))
                .copied()
                .ok_or(CompositorError::Platform(PlatformError::WindowNotFound(
                    WindowId(11),
                )))?;
        assert_eq!(r10.x, r11.x);
        assert!(r10.y < r11.y);
        Ok(())
    }

    #[test]
    fn uipi_elevated_window_emits_toast_without_blocking_healthy_windows()
    -> Result<(), CompositorError> {
        let hypr = HyprConfig::base_setup_defaults();
        let shell = ShellConfig::caelestia_defaults();
        let mut backend = MockBackend::with_default_monitors();
        backend.elevated_windows.insert(WindowId(50));

        let mut engine = CompositorEngine::new(hypr, shell, backend)?;
        engine.handle_platform_event(PlatformEvent::WindowCreated(make_window(
            50,
            "Elevated Admin",
            "AdminClass",
            "admin.exe",
        )))?;
        engine.handle_platform_event(PlatformEvent::WindowCreated(make_window(
            51,
            "Healthy App",
            "HealthyClass",
            "app.exe",
        )))?;

        assert!(engine.backend().rects.contains_key(&WindowId(51)));
        let events = engine.drain_events();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, IpcEvent::ErrorToast { .. }))
        );
        Ok(())
    }
}
