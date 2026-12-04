//! Workspace, floating/fullscreen state, and exclusive multi-monitor ownership.

use std::collections::HashMap;

use crate::dwindle::{DwindleTree, WindowId};
use crate::geometry::{MonitorId, PhysicalRect};

/// Identifies a standard numbered workspace (`1..=10`) or a named special workspace.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorkspaceId {
    Numbered(u8),
    Special(String),
}

impl WorkspaceId {
    /// Returns `true` if this workspace is a special overlay workspace.
    pub const fn is_special(&self) -> bool {
        matches!(self, Self::Special(_))
    }
}

/// Per-workspace window state separating tiled BSP nodes, floating rects, and fullscreen focus.
#[derive(Debug, Clone)]
struct WorkspaceState {
    tiled: DwindleTree,
    floating: HashMap<WindowId, PhysicalRect>,
    fullscreen: Option<WindowId>,
}

impl WorkspaceState {
    fn new(preserve_split: bool) -> Self {
        Self {
            tiled: DwindleTree::new(preserve_split),
            floating: HashMap::new(),
            fullscreen: None,
        }
    }
}

/// Manages exclusive per-monitor active workspaces, per-monitor special overlays,
/// and tiled/floating/fullscreen window placement.
#[derive(Debug, Clone)]
pub struct WorkspaceManager {
    active_per_monitor: HashMap<MonitorId, u8>,
    active_special_per_monitor: HashMap<MonitorId, String>,
    hide_special_on_workspace_change: bool,
    workspaces: HashMap<WorkspaceId, WorkspaceState>,
    window_owner: HashMap<WindowId, WorkspaceId>,
    preserve_split: bool,
}

impl WorkspaceManager {
    /// Creates a new workspace manager.
    pub fn new(preserve_split: bool, hide_special_on_workspace_change: bool) -> Self {
        Self {
            active_per_monitor: HashMap::new(),
            active_special_per_monitor: HashMap::new(),
            hide_special_on_workspace_change,
            workspaces: HashMap::new(),
            window_owner: HashMap::new(),
            preserve_split,
        }
    }

    /// Registers a monitor with an initial distinct active workspace if not already present.
    pub fn ensure_monitor(&mut self, monitor: MonitorId, preferred_ws: u8) {
        if self.active_per_monitor.contains_key(&monitor) {
            return;
        }
        let mut candidate = preferred_ws.max(1);
        while self.active_per_monitor.values().any(|&w| w == candidate) {
            candidate = candidate.saturating_add(1);
        }
        self.active_per_monitor.insert(monitor, candidate);
    }

    /// Switches `monitor` to numbered `workspace`, enforcing exclusive workspace-to-monitor
    /// ownership by swapping with whichever monitor currently holds `workspace` (Hyprland semantics).
    pub fn switch_monitor_workspace(&mut self, monitor: MonitorId, workspace: u8) {
        let prev = self.active_per_monitor.get(&monitor).copied();
        let holder = self
            .active_per_monitor
            .iter()
            .find_map(|(&m, &ws)| (m != monitor && ws == workspace).then_some(m));

        if let Some(other_monitor) = holder {
            if let Some(prev_ws) = prev {
                self.active_per_monitor.insert(other_monitor, prev_ws);
            } else {
                self.active_per_monitor.remove(&other_monitor);
            }
        }

        self.active_per_monitor.insert(monitor, workspace);
        if self.hide_special_on_workspace_change {
            self.active_special_per_monitor.remove(&monitor);
        }
    }

    /// Returns the active numbered workspace ID for `monitor`, defaulting to `1`.
    pub fn active_workspace(&self, monitor: MonitorId) -> u8 {
        self.active_per_monitor.get(&monitor).copied().unwrap_or(1)
    }

    /// Toggles a special workspace (e.g. `"special"`) on `monitor`.
    pub fn toggle_special(&mut self, monitor: MonitorId, name: &str) {
        if self
            .active_special_per_monitor
            .get(&monitor)
            .is_some_and(|cur| cur == name)
        {
            self.active_special_per_monitor.remove(&monitor);
        } else {
            self.active_special_per_monitor
                .insert(monitor, name.to_string());
        }
    }

    /// Returns the currently visible special workspace name on `monitor`, if any.
    pub fn active_special(&self, monitor: MonitorId) -> Option<&str> {
        self.active_special_per_monitor
            .get(&monitor)
            .map(String::as_str)
    }

    /// Adds a tiled window to `workspace`, moving it cleanly if already tracked elsewhere.
    pub fn add_tiled_window(
        &mut self,
        workspace: WorkspaceId,
        window: WindowId,
        target: Option<WindowId>,
        hint_rect: PhysicalRect,
    ) {
        self.remove_window(window);
        let preserve = self.preserve_split;
        let state = self
            .workspaces
            .entry(workspace.clone())
            .or_insert_with(|| WorkspaceState::new(preserve));
        if state.tiled.insert(window, target, hint_rect) {
            self.window_owner.insert(window, workspace);
        }
    }

    /// Adds a floating window with an explicit geometry rectangle to `workspace`.
    pub fn add_floating_window(
        &mut self,
        workspace: WorkspaceId,
        window: WindowId,
        rect: PhysicalRect,
    ) {
        self.remove_window(window);
        let preserve = self.preserve_split;
        let state = self
            .workspaces
            .entry(workspace.clone())
            .or_insert_with(|| WorkspaceState::new(preserve));
        state.floating.insert(window, rect);
        self.window_owner.insert(window, workspace);
    }

    /// Toggles fullscreen state for `window` within its owning workspace.
    pub fn set_fullscreen(&mut self, window: WindowId, enabled: bool) -> bool {
        let Some(owner) = self.window_owner.get(&window) else {
            return false;
        };
        let Some(state) = self.workspaces.get_mut(owner) else {
            return false;
        };
        if enabled {
            state.fullscreen = Some(window);
        } else if state.fullscreen == Some(window) {
            state.fullscreen = None;
        }
        true
    }

    /// Removes `window` from whichever workspace owns it.
    pub fn remove_window(&mut self, window: WindowId) -> bool {
        let Some(owner) = self.window_owner.remove(&window) else {
            return false;
        };
        let Some(state) = self.workspaces.get_mut(&owner) else {
            return false;
        };
        if state.fullscreen == Some(window) {
            state.fullscreen = None;
        }
        let removed_tiled = state.tiled.remove(window);
        let removed_float = state.floating.remove(&window).is_some();
        removed_tiled || removed_float
    }

    /// Computes window rects for `workspace` into `out`, reusing `out`'s allocation.
    pub fn layout_workspace_into(
        &self,
        workspace: &WorkspaceId,
        work_area: PhysicalRect,
        gaps_in: u32,
        gaps_out: u32,
        out: &mut Vec<(WindowId, PhysicalRect)>,
    ) {
        out.clear();
        let Some(state) = self.workspaces.get(workspace) else {
            return;
        };
        if let Some(fs_win) = state.fullscreen {
            out.push((fs_win, work_area));
            return;
        }
        state
            .tiled
            .compute_layout_into(work_area, gaps_in, gaps_out, out);
        out.extend(state.floating.iter().map(|(&id, &rect)| (id, rect)));
    }

    /// Convenience helper returning computed `(WindowId, PhysicalRect)` pairs for `workspace`.
    pub fn layout_workspace(
        &self,
        workspace: &WorkspaceId,
        work_area: PhysicalRect,
        gaps_in: u32,
        gaps_out: u32,
    ) -> Vec<(WindowId, PhysicalRect)> {
        let mut out = Vec::new();
        self.layout_workspace_into(workspace, work_area, gaps_in, gaps_out, &mut out);
        out
    }

    /// Lists all windows currently managed across all workspaces.
    pub fn all_windows(&self) -> Vec<WindowId> {
        self.window_owner.keys().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_workspace_ownership_swaps_between_monitors() {
        let mut mgr = WorkspaceManager::new(true, true);
        let mon_internal = MonitorId(1);
        let mon_external = MonitorId(2);

        mgr.ensure_monitor(mon_internal, 1);
        mgr.ensure_monitor(mon_external, 1);
        assert_eq!(mgr.active_workspace(mon_internal), 1);
        assert_eq!(mgr.active_workspace(mon_external), 2);

        // Switching external to workspace 1 swaps internal to workspace 2
        mgr.switch_monitor_workspace(mon_external, 1);
        assert_eq!(mgr.active_workspace(mon_external), 1);
        assert_eq!(mgr.active_workspace(mon_internal), 2);
    }

    #[test]
    fn special_workspace_is_per_monitor_and_hides_on_workspace_change() {
        let mut mgr = WorkspaceManager::new(true, true);
        let m1 = MonitorId(1);
        let m2 = MonitorId(2);

        mgr.toggle_special(m1, "special");
        assert_eq!(mgr.active_special(m1), Some("special"));
        assert_eq!(mgr.active_special(m2), None);

        mgr.switch_monitor_workspace(m1, 3);
        assert_eq!(mgr.active_special(m1), None);
    }

    #[test]
    fn separates_tiled_floating_and_fullscreen_layouts() {
        let mut mgr = WorkspaceManager::new(true, true);
        let area = PhysicalRect::new(0, 0, 1920, 1080);

        mgr.add_tiled_window(WorkspaceId::Numbered(1), WindowId(10), None, area);
        mgr.add_floating_window(
            WorkspaceId::Numbered(1),
            WindowId(20),
            PhysicalRect::new(200, 200, 640, 480),
        );

        let mut buf = Vec::new();
        mgr.layout_workspace_into(&WorkspaceId::Numbered(1), area, 4, 5, &mut buf);
        assert_eq!(buf.len(), 2);

        assert!(mgr.set_fullscreen(WindowId(10), true));
        mgr.layout_workspace_into(&WorkspaceId::Numbered(1), area, 4, 5, &mut buf);
        assert_eq!(buf, vec![(WindowId(10), area)]);
    }
}
