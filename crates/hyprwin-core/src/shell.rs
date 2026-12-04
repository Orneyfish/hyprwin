//! Caelestia-compatible shell configuration, drawer state, and edge-triggered idle machine.

use std::collections::HashSet;
use std::fmt;

use serde::Deserialize;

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

/// Error returned while parsing a Caelestia-compatible `shell.json` file.
#[derive(Debug)]
pub enum ShellConfigError {
    Json(serde_json::Error),
    UnknownStatusIcon(String),
    UnknownQuickToggle(String),
    InvalidIdleAction(String),
}

impl fmt::Display for ShellConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(err) => write!(f, "invalid shell.json: {err}"),
            Self::UnknownStatusIcon(id) => write!(f, "unknown status icon id `{id}`"),
            Self::UnknownQuickToggle(id) => write!(f, "unknown quick toggle id `{id}`"),
            Self::InvalidIdleAction(action) => write!(f, "invalid idleAction `{action}`"),
        }
    }
}

impl std::error::Error for ShellConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(err) => Some(err),
            Self::UnknownStatusIcon(_)
            | Self::UnknownQuickToggle(_)
            | Self::InvalidIdleAction(_) => None,
        }
    }
}

impl From<serde_json::Error> for ShellConfigError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

impl StatusIconId {
    fn parse(raw: &str) -> Result<Self, ShellConfigError> {
        match raw {
            "lockStatus" => Ok(Self::LockStatus),
            "audio" => Ok(Self::Audio),
            "microphone" => Ok(Self::Microphone),
            "kbLayout" => Ok(Self::KbLayout),
            "network" => Ok(Self::Network),
            "bluetooth" => Ok(Self::Bluetooth),
            "battery" => Ok(Self::Battery),
            other => Err(ShellConfigError::UnknownStatusIcon(other.to_string())),
        }
    }
}

impl QuickToggleId {
    fn parse(raw: &str) -> Result<Self, ShellConfigError> {
        match raw {
            "wifi" => Ok(Self::Wifi),
            "bluetooth" => Ok(Self::Bluetooth),
            "display" => Ok(Self::Display),
            "rog" => Ok(Self::Rog),
            "mic" => Ok(Self::Mic),
            "settings" => Ok(Self::Settings),
            "gameMode" => Ok(Self::GameMode),
            "dnd" => Ok(Self::Dnd),
            "vpn" => Ok(Self::Vpn),
            other => Err(ShellConfigError::UnknownQuickToggle(other.to_string())),
        }
    }
}

impl IdleAction {
    fn parse(raw: &str) -> Result<Self, ShellConfigError> {
        match raw.trim() {
            "lock" => Ok(Self::Lock),
            "dpms off" => Ok(Self::DpmsOff),
            "dpms on" => Ok(Self::DpmsOn),
            "suspendThenHibernate" => Ok(Self::SuspendThenHibernate),
            other => Err(ShellConfigError::InvalidIdleAction(other.to_string())),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawShellJson {
    appearance: Option<RawAppearance>,
    background: Option<RawBackground>,
    bar: Option<RawBar>,
    general: Option<RawGeneral>,
    launcher: Option<RawLauncher>,
    services: Option<RawServices>,
    utilities: Option<RawUtilities>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawAppearance {
    transparency: Option<RawEnabledFlag>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawEnabledFlag {
    enabled: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawBackground {
    wallpaper_enabled: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawBar {
    persistent: Option<bool>,
    show_on_hover: Option<bool>,
    status_icons: Option<Vec<RawToggleEntry>>,
    tray: Option<RawTray>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawTray {
    background: Option<bool>,
    recolour: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct RawToggleEntry {
    id: String,
    enabled: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawGeneral {
    apps: Option<RawApps>,
    idle: Option<RawIdle>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawApps {
    terminal: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawIdle {
    timeouts: Option<Vec<RawIdleTimeout>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIdleTimeout {
    enabled: Option<bool>,
    timeout: u64,
    idle_action: RawIdleAction,
    return_action: Option<RawIdleAction>,
    inhibit_when_audio: Option<bool>,
    inhibit_when_charging: Option<bool>,
    respect_inhibitors: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawIdleAction {
    String(String),
    Array(Vec<String>),
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawLauncher {
    show_on_hover: Option<bool>,
    use_fuzzy: Option<RawUseFuzzy>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawUseFuzzy {
    apps: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawServices {
    gpu_type: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawUtilities {
    quick_toggles: Option<Vec<RawToggleEntry>>,
}

impl ShellConfig {
    /// Parses a Caelestia-compatible `shell.json` string into [`ShellConfig`].
    ///
    /// Missing sections fall back to [`ShellConfig::caelestia_defaults`], unknown optional fields
    /// are ignored, and `idleAction` accepts either a string (e.g. `"lock"`, `"dpms off"`) or a
    /// single-element string array (e.g. `["suspendThenHibernate"]`).
    ///
    /// # Errors
    /// Returns [`ShellConfigError`] if the JSON is malformed or contains unrecognized icon IDs,
    /// quick toggle IDs, or `idleAction` entries.
    pub fn from_caelestia_json(input: &str) -> Result<Self, ShellConfigError> {
        let raw: RawShellJson = serde_json::from_str(input)?;
        let defaults = Self::caelestia_defaults();

        let transparency_enabled = raw
            .appearance
            .and_then(|a| a.transparency)
            .and_then(|t| t.enabled)
            .unwrap_or(defaults.transparency_enabled);

        let wallpaper_enabled = raw
            .background
            .and_then(|b| b.wallpaper_enabled)
            .unwrap_or(defaults.wallpaper_enabled);

        let bar = parse_bar_config(raw.bar, defaults.bar)?;
        let launcher = parse_launcher_config(raw.launcher, defaults.launcher);

        let raw_general = raw.general.unwrap_or_default();
        let terminal_apps = raw_general
            .apps
            .and_then(|a| a.terminal)
            .unwrap_or(defaults.terminal_apps);
        let idle_timeouts = match raw_general.idle.and_then(|i| i.timeouts) {
            Some(list) => parse_idle_timeouts(list)?,
            None => defaults.idle_timeouts,
        };

        let gpu_type = raw
            .services
            .and_then(|s| s.gpu_type)
            .unwrap_or(defaults.gpu_type);

        let quick_toggles = match raw.utilities.and_then(|u| u.quick_toggles) {
            Some(entries) => entries
                .into_iter()
                .map(|entry| {
                    Ok(ToggleEntry {
                        id: QuickToggleId::parse(&entry.id)?,
                        enabled: entry.enabled,
                    })
                })
                .collect::<Result<Vec<_>, ShellConfigError>>()?,
            None => defaults.quick_toggles,
        };

        Ok(Self {
            transparency_enabled,
            wallpaper_enabled,
            bar,
            launcher,
            terminal_apps,
            gpu_type,
            quick_toggles,
            idle_timeouts,
        })
    }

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

fn parse_bar_config(
    raw_bar: Option<RawBar>,
    default_bar: BarConfig,
) -> Result<BarConfig, ShellConfigError> {
    let Some(raw) = raw_bar else {
        return Ok(default_bar);
    };
    let status_icons = match raw.status_icons {
        Some(entries) => entries
            .into_iter()
            .map(|entry| {
                Ok(ToggleEntry {
                    id: StatusIconId::parse(&entry.id)?,
                    enabled: entry.enabled,
                })
            })
            .collect::<Result<Vec<_>, ShellConfigError>>()?,
        None => default_bar.status_icons,
    };
    let tray = match raw.tray {
        Some(raw_tray) => TrayConfig {
            background: raw_tray.background.unwrap_or(default_bar.tray.background),
            recolour: raw_tray.recolour.unwrap_or(default_bar.tray.recolour),
        },
        None => default_bar.tray,
    };
    Ok(BarConfig {
        persistent: raw.persistent.unwrap_or(default_bar.persistent),
        show_on_hover: raw.show_on_hover.unwrap_or(default_bar.show_on_hover),
        tray,
        status_icons,
    })
}

const fn parse_launcher_config(
    raw_launcher: Option<RawLauncher>,
    default_launcher: LauncherConfig,
) -> LauncherConfig {
    let Some(raw) = raw_launcher else {
        return default_launcher;
    };
    let fuzzy_apps = match raw.use_fuzzy {
        Some(fuzzy) => match fuzzy.apps {
            Some(v) => v,
            None => default_launcher.fuzzy_apps,
        },
        None => default_launcher.fuzzy_apps,
    };
    let show_on_hover = match raw.show_on_hover {
        Some(v) => v,
        None => default_launcher.show_on_hover,
    };
    LauncherConfig {
        show_on_hover,
        fuzzy_apps,
    }
}

fn parse_idle_timeouts(
    raw_timeouts: Vec<RawIdleTimeout>,
) -> Result<Vec<IdleTimeoutRule>, ShellConfigError> {
    raw_timeouts
        .into_iter()
        .map(|entry| {
            let action = parse_raw_idle_action(&entry.idle_action)?;
            let return_dpms_on = match entry.return_action.as_ref() {
                Some(ret) => parse_raw_idle_action(ret)? == IdleAction::DpmsOn,
                None => false,
            };
            Ok(IdleTimeoutRule {
                enabled: entry.enabled.unwrap_or(true),
                timeout_secs: entry.timeout,
                action,
                return_dpms_on,
                inhibitors: IdleInhibitors {
                    when_audio: entry.inhibit_when_audio.unwrap_or(false),
                    when_charging: entry.inhibit_when_charging.unwrap_or(false),
                    respect_app_inhibitors: entry.respect_inhibitors.unwrap_or(false),
                },
            })
        })
        .collect()
}

fn parse_raw_idle_action(raw: &RawIdleAction) -> Result<IdleAction, ShellConfigError> {
    match raw {
        RawIdleAction::String(s) => IdleAction::parse(s),
        RawIdleAction::Array(items) => match items.as_slice() {
            [single] => IdleAction::parse(single),
            _ => Err(ShellConfigError::InvalidIdleAction(format!("{items:?}"))),
        },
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
        assert_eq!(actions, Vec::new());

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

    #[test]
    fn parses_base_shell_json_with_exact_defaults_parity() -> Result<(), ShellConfigError> {
        let json = include_str!("../../../configs/base/shell.json");
        let parsed = ShellConfig::from_caelestia_json(json)?;
        assert_eq!(parsed, ShellConfig::caelestia_defaults());
        Ok(())
    }

    #[test]
    fn ignores_unknown_optional_fields_and_rejects_invalid_idle_action() {
        let with_unknown = r#"{
            "unknownTopLevel": { "nested": 123 },
            "bar": { "persistent": true, "customFlag": "ignored" },
            "general": {
                "idle": {
                    "timeouts": [
                        { "timeout": 60, "idleAction": ["lock"] }
                    ]
                }
            }
        }"#;
        let parsed = ShellConfig::from_caelestia_json(with_unknown);
        assert!(parsed.is_ok());
        if let Ok(cfg) = parsed {
            assert!(cfg.bar.persistent);
            assert_eq!(cfg.idle_timeouts.len(), 1);
            assert_eq!(cfg.idle_timeouts[0].action, IdleAction::Lock);
        }

        let bad_array = r#"{
            "general": {
                "idle": {
                    "timeouts": [
                        { "timeout": 60, "idleAction": ["lock", "dpms off"] }
                    ]
                }
            }
        }"#;
        assert!(matches!(
            ShellConfig::from_caelestia_json(bad_array),
            Err(ShellConfigError::InvalidIdleAction(_))
        ));
    }
}
