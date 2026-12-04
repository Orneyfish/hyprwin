//! Caelestia-compatible shell configuration, drawer state, and edge-triggered idle machine.

use std::collections::HashSet;

use crate::ipc::DrawerTarget;

/// Top-level shell configuration mirroring `configs/base/shell.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellConfig {
    pub transparency_enabled: bool,
    pub wallpaper_enabled: bool,
    pub bar: BarConfig,
    pub launcher: LauncherConfig,
    pub terminal_apps: Vec<String>,
    pub gpu_type: String,
    pub quick_toggles: Vec<ToggleEntry<QuickToggleId>>,
    pub idle_timeouts: Vec<IdleTimeoutRule>,
}

/// Top bar visibility, status icons, and tray behavior.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarConfig {
    pub persistent: bool,
    pub show_on_hover: bool,
    pub tray: TrayConfig,
    pub status_icons: Vec<ToggleEntry<StatusIconId>>,
}

/// System tray visual styling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayConfig {
    pub background: bool,
    pub recolour: bool,
}

/// App launcher interaction settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LauncherConfig {
    pub show_on_hover: bool,
    pub fuzzy_apps: bool,
}

/// Enabled/disabled toggle entry with stable ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToggleEntry<T> {
    pub id: T,
    pub enabled: bool,
}

/// Status icons displayed on the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusIconId {
    LockStatus,
    Audio,
    Microphone,
    KbLayout,
    Network,
    Bluetooth,
    Battery,
}

/// Quick toggles exposed in the shell sidebar/utilities drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuickToggleId {
    Wifi,
    Bluetooth,
    Display,
    Rog,
    Mic,
    Settings,
    GameMode,
    Dnd,
    Vpn,
}

/// Idle timeout action triggered after inactivity or upon user wake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleAction {
    Lock,
    DpmsOff,
    DpmsOn,
    SuspendThenHibernate,
}

/// Inhibitor conditions governing when an idle rule is suppressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleInhibitors {
    pub when_audio: bool,
    pub when_charging: bool,
    pub respect_app_inhibitors: bool,
}

/// Single idle stage rule matching `general.idle.timeouts` in `shell.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleTimeoutRule {
    pub enabled: bool,
    pub timeout_secs: u64,
    pub action: IdleAction,
    pub return_dpms_on: bool,
    pub inhibitors: IdleInhibitors,
}

impl ShellConfig {
    /// Returns Windows-aligned defaults matching `configs/base/shell.json`.
    pub fn caelestia_defaults() -> Self {
        Self {
            transparency_enabled: true,
            wallpaper_enabled: true,
            bar: BarConfig {
                persistent: false,
                show_on_hover: true,
                tray: TrayConfig {
                    background: true,
                    recolour: true,
                },
                status_icons: default_status_icons(),
            },
            launcher: LauncherConfig {
                show_on_hover: false,
                fuzzy_apps: true,
            },
            terminal_apps: vec![
                "wezterm".to_string(),
                "alacritty".to_string(),
                "wt".to_string(),
            ],
            gpu_type: "Nvidia".to_string(),
            quick_toggles: default_quick_toggles(),
            idle_timeouts: default_idle_timeouts(),
        }
    }
}

/// Edge-triggered idle evaluator ensuring each timeout stage fires at most once
/// per inactivity period regardless of rule ordering or polling cadence.
#[derive(Debug, Clone)]
pub struct IdleMachine {
    sorted_rules: Vec<IdleTimeoutRule>,
    fired_stages: Vec<bool>,
    dpms_is_off: bool,
}

impl IdleMachine {
    /// Constructs an idle state machine from unsorted `rules`, sorting ascending by `timeout_secs`.
    pub fn new(mut rules: Vec<IdleTimeoutRule>) -> Self {
        rules.sort_by_key(|r| r.timeout_secs);
        let len = rules.len();
        Self {
            sorted_rules: rules,
            fired_stages: vec![false; len],
            dpms_is_off: false,
        }
    }

    /// Evaluates elapsed `idle_secs` and emits newly crossed [`IdleAction`]s into `out` in order.
    pub fn advance(
        &mut self,
        idle_secs: u64,
        is_charging: bool,
        audio_active: bool,
        has_app_inhibitor: bool,
        out: &mut Vec<IdleAction>,
    ) {
        out.clear();
        for (idx, rule) in self.sorted_rules.iter().enumerate() {
            if self.fired_stages[idx] || !rule.enabled || idle_secs < rule.timeout_secs {
                continue;
            }
            if rule.inhibitors.when_charging && is_charging {
                continue;
            }
            if rule.inhibitors.when_audio && audio_active {
                continue;
            }
            if rule.inhibitors.respect_app_inhibitors && has_app_inhibitor {
                continue;
            }
            self.fired_stages[idx] = true;
            if rule.action == IdleAction::DpmsOff && rule.return_dpms_on {
                self.dpms_is_off = true;
            }
            out.push(rule.action);
        }
    }

    /// Resets stage tracking upon user input, returning `Some(IdleAction::DpmsOn)` if DPMS was off.
    pub fn on_user_activity(&mut self) -> Option<IdleAction> {
        self.fired_stages.fill(false);
        if self.dpms_is_off {
            self.dpms_is_off = false;
            Some(IdleAction::DpmsOn)
        } else {
            None
        }
    }
}

fn default_status_icons() -> Vec<ToggleEntry<StatusIconId>> {
    vec![
        ToggleEntry {
            id: StatusIconId::LockStatus,
            enabled: true,
        },
        ToggleEntry {
            id: StatusIconId::Audio,
            enabled: true,
        },
        ToggleEntry {
            id: StatusIconId::Microphone,
            enabled: false,
        },
        ToggleEntry {
            id: StatusIconId::KbLayout,
            enabled: false,
        },
        ToggleEntry {
            id: StatusIconId::Network,
            enabled: true,
        },
        ToggleEntry {
            id: StatusIconId::Bluetooth,
            enabled: true,
        },
        ToggleEntry {
            id: StatusIconId::Battery,
            enabled: true,
        },
    ]
}

fn default_quick_toggles() -> Vec<ToggleEntry<QuickToggleId>> {
    vec![
        ToggleEntry {
            id: QuickToggleId::Wifi,
            enabled: true,
        },
        ToggleEntry {
            id: QuickToggleId::Bluetooth,
            enabled: true,
        },
        ToggleEntry {
            id: QuickToggleId::Display,
            enabled: true,
        },
        ToggleEntry {
            id: QuickToggleId::Rog,
            enabled: true,
        },
        ToggleEntry {
            id: QuickToggleId::Mic,
            enabled: true,
        },
        ToggleEntry {
            id: QuickToggleId::Settings,
            enabled: true,
        },
        ToggleEntry {
            id: QuickToggleId::GameMode,
            enabled: true,
        },
        ToggleEntry {
            id: QuickToggleId::Dnd,
            enabled: true,
        },
        ToggleEntry {
            id: QuickToggleId::Vpn,
            enabled: false,
        },
    ]
}

fn default_idle_timeouts() -> Vec<IdleTimeoutRule> {
    vec![
        IdleTimeoutRule {
            enabled: true,
            timeout_secs: 180,
            action: IdleAction::Lock,
            return_dpms_on: false,
            inhibitors: IdleInhibitors {
                when_audio: false,
                when_charging: true,
                respect_app_inhibitors: true,
            },
        },
        IdleTimeoutRule {
            enabled: true,
            timeout_secs: 300,
            action: IdleAction::DpmsOff,
            return_dpms_on: true,
            inhibitors: IdleInhibitors {
                when_audio: false,
                when_charging: false,
                respect_app_inhibitors: true,
            },
        },
        IdleTimeoutRule {
            enabled: true,
            timeout_secs: 600,
            action: IdleAction::SuspendThenHibernate,
            return_dpms_on: false,
            inhibitors: IdleInhibitors {
                when_audio: false,
                when_charging: true,
                respect_app_inhibitors: true,
            },
        },
    ]
}

/// Live UI drawer visibility state driven by IPC and keybinds.
#[derive(Debug, Default)]
pub struct ShellState {
    open_drawers: HashSet<DrawerTarget>,
    bar_hovered: bool,
}

impl ShellState {
    /// Creates an initial shell state with all drawers closed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Toggles `target` open/closed and returns the new visibility state.
    pub fn toggle_drawer(&mut self, target: DrawerTarget) -> bool {
        if self.open_drawers.remove(&target) {
            false
        } else {
            self.open_drawers.insert(target);
            true
        }
    }

    /// Updates pointer hover state for `bar.showOnHover`.
    pub const fn set_bar_hovered(&mut self, hovered: bool) {
        self.bar_hovered = hovered;
    }

    /// Returns whether the bar should currently be visible on screen.
    pub fn is_bar_visible(&self, config: &BarConfig) -> bool {
        config.persistent
            || self.open_drawers.contains(&DrawerTarget::Bar)
            || (config.show_on_hover && self.bar_hovered)
    }

    /// Returns `true` if `target` drawer is explicitly open.
    pub fn is_drawer_open(&self, target: DrawerTarget) -> bool {
        self.open_drawers.contains(&target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_triggered_idle_machine_fires_each_stage_once_and_restores_dpms() {
        let cfg = ShellConfig::caelestia_defaults();
        let mut machine = IdleMachine::new(cfg.idle_timeouts);
        let mut actions = Vec::new();

        // Charging inhibits Lock(180) and Suspend(600), allows DpmsOff(300) once.
        machine.advance(350, true, false, false, &mut actions);
        assert_eq!(actions, vec![IdleAction::DpmsOff]);

        // Subsequent poll at higher idle time does not re-fire DpmsOff.
        machine.advance(700, true, false, false, &mut actions);
        assert!(actions.is_empty());

        // User wakes machine -> emits DpmsOn and resets stage flags.
        assert_eq!(machine.on_user_activity(), Some(IdleAction::DpmsOn));
        assert_eq!(machine.on_user_activity(), None);

        // On battery, coarse jump to 650s fires all three stages in ascending order.
        machine.advance(650, false, false, false, &mut actions);
        assert_eq!(
            actions,
            vec![
                IdleAction::Lock,
                IdleAction::DpmsOff,
                IdleAction::SuspendThenHibernate
            ]
        );
    }

    #[test]
    fn bar_visibility_respects_hover_and_toggle() {
        let cfg = ShellConfig::caelestia_defaults();
        let mut state = ShellState::new();
        assert!(!state.is_bar_visible(&cfg.bar));

        state.set_bar_hovered(true);
        assert!(state.is_bar_visible(&cfg.bar));

        state.set_bar_hovered(false);
        assert!(state.toggle_drawer(DrawerTarget::Bar));
        assert!(state.is_bar_visible(&cfg.bar));
    }
}
