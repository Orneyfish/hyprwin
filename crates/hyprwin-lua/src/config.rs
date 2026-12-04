//! Typed configuration model and compile-at-load fast paths for `HyprWin` Lua (`hl.*`) configs.

use std::fmt;

use hyprwin_core::{
    CubicBezier, DispatchCommand, IpcRequest, MonitorModeRule, MonitorPositionRule, MonitorRule,
    Rgba, parse_cli_args,
};

/// Complete runtime configuration produced by evaluating `hyprland.lua`.
#[derive(Debug, Clone, PartialEq)]
pub struct HyprConfig {
    pub general: GeneralConfig,
    pub decoration: DecorationConfig,
    pub dwindle: DwindleConfig,
    pub input: InputConfig,
    pub misc: MiscConfig,
    pub game_detection: GameDetectionConfig,
    pub monitors: Vec<MonitorRule>,
    pub gestures: Vec<GestureSpec>,
    pub curves: Vec<NamedCurve>,
    pub animations: Vec<AnimationSpec>,
    pub workspace_rules: Vec<WorkspaceRuleSpec>,
    pub layer_rules: Vec<LayerRuleSpec>,
    pub window_rules: Vec<WindowRuleSpec>,
    pub keybinds: Vec<KeybindSpec>,
    pub env: Vec<EnvVarSpec>,
    pub execs: Vec<ExecSpec>,
}

/// Window snapping parameters under `general.snap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapConfig {
    pub enabled: bool,
    pub window_gap: u32,
    pub monitor_gap: u32,
    pub respect_gaps: bool,
}

/// General layout, gaps, and border configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneralConfig {
    pub gaps_in: u32,
    pub gaps_out: u32,
    pub gaps_workspaces: u32,
    pub border_size: u32,
    pub active_border: Rgba,
    pub inactive_border: Rgba,
    pub pinned_border_start: Rgba,
    pub pinned_border_end: Rgba,
    pub resize_on_border: bool,
    pub no_focus_fallback: bool,
    pub allow_tearing: bool,
    pub snap: SnapConfig,
}

/// Rounding, blur, shadow, and inactive window dimming.
#[derive(Debug, Clone, PartialEq)]
pub struct DecorationConfig {
    pub rounding: u32,
    pub rounding_power: f32,
    pub blur: BlurConfig,
    pub shadow: ShadowConfig,
    pub dim_inactive: bool,
    pub dim_strength: f32,
    pub dim_special: f32,
}

/// Compositor blur parameters (applied to `HyprWin` shell surfaces; `xray` samples blurred wallpaper).
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct BlurConfig {
    pub enabled: bool,
    pub xray: bool,
    pub special: bool,
    pub new_optimizations: bool,
    pub size: u32,
    pub passes: u32,
    pub brightness: f32,
    pub noise: f32,
    pub contrast: f32,
    pub vibrancy: f32,
    pub vibrancy_darkness: f32,
}

/// Window drop shadow parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowConfig {
    pub enabled: bool,
    pub range: u32,
    pub offset: (i32, i32),
    pub render_power: u32,
    pub color: Rgba,
}

/// Dwindle BSP tiling behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DwindleConfig {
    pub preserve_split: bool,
    pub smart_split: bool,
    pub smart_resizing: bool,
}

/// Keyboard, mouse, and touchpad behavior.
#[derive(Debug, Clone, PartialEq)]
pub struct InputConfig {
    pub kb_layout: String,
    pub numlock_by_default: bool,
    pub repeat_delay_ms: u32,
    pub repeat_rate_hz: u32,
    pub follow_mouse: u8,
    pub touchpad: TouchpadConfig,
}

/// Touchpad gesture/input settings (`custom/general.lua` overrides `clickfinger_behavior = false`).
#[derive(Debug, Clone, PartialEq)]
pub struct TouchpadConfig {
    pub natural_scroll: bool,
    pub disable_while_typing: bool,
    pub clickfinger_behavior: bool,
    pub scroll_factor: f32,
}

/// Miscellaneous compositor behavior.
#[derive(Debug, Clone, PartialEq)]
pub struct MiscConfig {
    pub background_color: Rgba,
    pub vrr: u8,
    pub hide_special_on_workspace_change: bool,
    pub zoom_factor: f32,
    pub focus_on_activate: bool,
}

/// Windows-native fullscreen/tearing game bypass policy (replaces Linux `*.exe` title heuristic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameDetectionConfig {
    pub use_quns_fullscreen: bool,
    pub process_allowlist: Vec<String>,
}

/// Multi-finger Precision Touchpad gesture binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GestureSpec {
    pub fingers: u8,
    pub direction: String,
    pub action: String,
}

/// A named animation curve registered via `hl.curve(...)`.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedCurve {
    pub name: String,
    pub bezier: CubicBezier,
}

/// An animation leaf rule registered via `hl.animation(...)`.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationSpec {
    pub leaf: String,
    pub enabled: bool,
    pub speed: f32,
    pub bezier: String,
    pub style: Option<String>,
}

/// Workspace rule registered via `hl.workspace_rule(...)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRuleSpec {
    pub workspace: String,
    pub gaps_out: Option<u32>,
}

/// Layer rule registered via `hl.layer_rule(...)`.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerRuleSpec {
    pub namespace: String,
    pub blur: Option<bool>,
    pub xray: Option<bool>,
    pub no_anim: Option<bool>,
    pub ignore_alpha: Option<f32>,
}

/// Window matching and behavior override registered via `hl.window_rule(...)`.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowRuleSpec {
    pub match_class: Option<String>,
    pub match_title: Option<String>,
    pub match_process: Option<String>,
    pub match_pin: Option<bool>,
    pub match_float: Option<bool>,
    pub float: Option<bool>,
    pub center: Option<bool>,
    pub pin: Option<bool>,
    pub keep_aspect_ratio: Option<bool>,
    pub immediate: Option<bool>,
    pub no_shadow: Option<bool>,
    pub no_blur: Option<bool>,
    pub size: Option<(String, String)>,
    pub move_pos: Option<(String, String)>,
    pub border_color: Option<String>,
}

/// Environment variable registered via `hl.env(...)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvVarSpec {
    pub key: String,
    pub value: String,
}

/// Autostart command registered via `hl.exec_once(...)` / `execs.lua`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecSpec {
    pub command: String,
    pub once: bool,
}

/// Pre-compiled zero-spawn action executed by the hotkey dispatcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompiledAction {
    ShellIpc(IpcRequest),
    InternalDispatch(DispatchCommand),
    Exec(String),
    LuaCallback(u32),
}

/// Keybinding specification registered via `hl.bind(...)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindSpec {
    pub combo: String,
    pub raw_action: String,
    pub compiled: CompiledAction,
    pub description: Option<String>,
    pub locked: bool,
    pub repeating: bool,
    pub release: bool,
}

/// Compiles a raw bind action string at config-load time, turning `hyprwin ...`,
/// `ipc:...`, and `qs -c ... ipc call ...` into direct in-process [`CompiledAction`]
/// variants so hotkeys never pay `CreateProcessW` spawn latency.
pub fn compile_bind_action(raw: &str) -> CompiledAction {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("ipc:") {
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        if let Ok(req) = parse_cli_args(&tokens) {
            return match req {
                IpcRequest::Dispatch(cmd) => CompiledAction::InternalDispatch(cmd),
                other => CompiledAction::ShellIpc(other),
            };
        }
    }

    if let Some(rest) = trimmed
        .strip_prefix("hyprwin ")
        .or_else(|| trimmed.strip_prefix("hyprwin.exe "))
    {
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        if let Ok(req) = parse_cli_args(&tokens) {
            return match req {
                IpcRequest::Dispatch(cmd) => CompiledAction::InternalDispatch(cmd),
                other => CompiledAction::ShellIpc(other),
            };
        }
    }

    if let Some((_, after_ipc)) = trimmed.split_once(" ipc call ") {
        let tokens: Vec<&str> = after_ipc.split_whitespace().collect();
        if let Ok(req) = parse_cli_args(&tokens) {
            return CompiledAction::ShellIpc(req);
        }
    }

    CompiledAction::Exec(trimmed.to_string())
}

/// Errors returned when validating [`HyprConfig`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigValidationError {
    InvalidZoomFactor,
    InvalidDimStrength,
    InvalidScrollFactor,
    InvalidRepeatRate,
    EmptyMonitorRuleOrder,
}

impl fmt::Display for ConfigValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidZoomFactor => f.write_str("misc.zoom_factor must be within [1.0, 3.0]"),
            Self::InvalidDimStrength => {
                f.write_str("decoration dim strengths must be within [0.0, 1.0]")
            }
            Self::InvalidScrollFactor => {
                f.write_str("input.touchpad.scroll_factor must be positive and finite")
            }
            Self::InvalidRepeatRate => f.write_str("input.repeat_rate_hz must be > 0"),
            Self::EmptyMonitorRuleOrder => f.write_str("at least one monitor rule is required"),
        }
    }
}

impl std::error::Error for ConfigValidationError {}

impl HyprConfig {
    /// Returns the baseline Windows-v2 configuration modeled on the user's active
    /// `~/.config/hypr/` setup (`docs/BASE_SETUP.md`).
    pub fn base_setup_defaults() -> Self {
        Self {
            general: default_general(),
            decoration: default_decoration(),
            dwindle: DwindleConfig {
                preserve_split: true,
                smart_split: false,
                smart_resizing: false,
            },
            input: default_input(),
            misc: MiscConfig {
                background_color: Rgba::new(0x19, 0x12, 0x0c, 0xFF),
                vrr: 0,
                hide_special_on_workspace_change: true,
                zoom_factor: 1.0,
                focus_on_activate: true,
            },
            game_detection: GameDetectionConfig {
                use_quns_fullscreen: true,
                process_allowlist: vec!["javaw.exe".to_string()],
            },
            monitors: default_monitors(),
            gestures: default_gestures(),
            curves: default_curves(),
            animations: default_animations(),
            workspace_rules: vec![WorkspaceRuleSpec {
                workspace: "special:special".to_string(),
                gaps_out: Some(30),
            }],
            layer_rules: default_layer_rules(),
            window_rules: default_window_rules(),
            keybinds: default_keybinds(),
            env: Vec::new(),
            execs: Vec::new(),
        }
    }

    /// Validates numeric invariants before applying a live config swap.
    ///
    /// # Errors
    /// Returns [`ConfigValidationError`] if any setting violates bounds.
    pub fn validate(&self) -> Result<(), ConfigValidationError> {
        if !(1.0..=3.0).contains(&self.misc.zoom_factor) || !self.misc.zoom_factor.is_finite() {
            return Err(ConfigValidationError::InvalidZoomFactor);
        }
        if !(0.0..=1.0).contains(&self.decoration.dim_strength)
            || !(0.0..=1.0).contains(&self.decoration.dim_special)
        {
            return Err(ConfigValidationError::InvalidDimStrength);
        }
        if self.input.touchpad.scroll_factor <= 0.0
            || !self.input.touchpad.scroll_factor.is_finite()
        {
            return Err(ConfigValidationError::InvalidScrollFactor);
        }
        if self.input.repeat_rate_hz == 0 {
            return Err(ConfigValidationError::InvalidRepeatRate);
        }
        if self.monitors.is_empty() {
            return Err(ConfigValidationError::EmptyMonitorRuleOrder);
        }
        Ok(())
    }
}

fn default_general() -> GeneralConfig {
    GeneralConfig {
        gaps_in: 4,
        gaps_out: 5,
        gaps_workspaces: 50,
        border_size: 1,
        active_border: Rgba::new(0x50, 0x45, 0x3a, 0x77),
        inactive_border: Rgba::new(0x21, 0x1a, 0x14, 0x33),
        pinned_border_start: Rgba::new(0xfb, 0xba, 0x73, 0xAA),
        pinned_border_end: Rgba::new(0xfb, 0xba, 0x73, 0x77),
        resize_on_border: true,
        no_focus_fallback: true,
        allow_tearing: true,
        snap: SnapConfig {
            enabled: true,
            window_gap: 4,
            monitor_gap: 5,
            respect_gaps: true,
        },
    }
}

fn default_decoration() -> DecorationConfig {
    DecorationConfig {
        rounding: 18,
        rounding_power: 2.5,
        blur: BlurConfig {
            enabled: true,
            xray: true,
            special: false,
            new_optimizations: true,
            size: 10,
            passes: 3,
            brightness: 1.0,
            noise: 0.05,
            contrast: 0.89,
            vibrancy: 0.5,
            vibrancy_darkness: 0.5,
        },
        shadow: ShadowConfig {
            enabled: true,
            range: 20,
            offset: (0, 2),
            render_power: 4,
            color: Rgba::new(0x00, 0x00, 0x00, 0x20),
        },
        dim_inactive: true,
        dim_strength: 0.05,
        dim_special: 0.2,
    }
}

fn default_input() -> InputConfig {
    InputConfig {
        kb_layout: "us".to_string(),
        numlock_by_default: true,
        repeat_delay_ms: 250,
        repeat_rate_hz: 35,
        follow_mouse: 1,
        touchpad: TouchpadConfig {
            natural_scroll: true,
            disable_while_typing: true,
            clickfinger_behavior: false,
            scroll_factor: 0.7,
        },
    }
}

fn default_monitors() -> Vec<MonitorRule> {
    vec![
        MonitorRule {
            output: "internal".to_string(),
            mode: MonitorModeRule::Preferred,
            position: MonitorPositionRule::Fixed { x: 0, y: 0 },
            scale: 1.0,
        },
        MonitorRule {
            output: String::new(),
            mode: MonitorModeRule::HighRes,
            position: MonitorPositionRule::AutoRight,
            scale: 1.0,
        },
    ]
}

fn default_gestures() -> Vec<GestureSpec> {
    vec![
        GestureSpec {
            fingers: 3,
            direction: "swipe".to_string(),
            action: "move".to_string(),
        },
        GestureSpec {
            fingers: 3,
            direction: "pinch".to_string(),
            action: "fullscreen".to_string(),
        },
        GestureSpec {
            fingers: 4,
            direction: "horizontal".to_string(),
            action: "workspace".to_string(),
        },
        GestureSpec {
            fingers: 4,
            direction: "up".to_string(),
            action: "ipc:drawers toggle dashboard".to_string(),
        },
    ]
}

fn default_curves() -> Vec<NamedCurve> {
    vec![
        NamedCurve {
            name: "expressiveFastSpatial".to_string(),
            bezier: CubicBezier::EXPRESSIVE_FAST_SPATIAL,
        },
        NamedCurve {
            name: "expressiveSlowSpatial".to_string(),
            bezier: CubicBezier::EXPRESSIVE_SLOW_SPATIAL,
        },
        NamedCurve {
            name: "expressiveDefaultSpatial".to_string(),
            bezier: CubicBezier::EXPRESSIVE_DEFAULT_SPATIAL,
        },
        NamedCurve {
            name: "emphasizedDecel".to_string(),
            bezier: CubicBezier::EMPHASIZED_DECEL,
        },
        NamedCurve {
            name: "emphasizedAccel".to_string(),
            bezier: CubicBezier::EMPHASIZED_ACCEL,
        },
        NamedCurve {
            name: "standardDecel".to_string(),
            bezier: CubicBezier::STANDARD_DECEL,
        },
        NamedCurve {
            name: "menu_decel".to_string(),
            bezier: CubicBezier::MENU_DECEL,
        },
        NamedCurve {
            name: "menu_accel".to_string(),
            bezier: CubicBezier::MENU_ACCEL,
        },
        NamedCurve {
            name: "stall".to_string(),
            bezier: CubicBezier::STALL,
        },
    ]
}

fn default_animations() -> Vec<AnimationSpec> {
    vec![
        AnimationSpec {
            leaf: "windowsIn".to_string(),
            enabled: true,
            speed: 3.0,
            bezier: "emphasizedDecel".to_string(),
            style: Some("popin 80%".to_string()),
        },
        AnimationSpec {
            leaf: "windowsOut".to_string(),
            enabled: true,
            speed: 2.0,
            bezier: "emphasizedDecel".to_string(),
            style: Some("popin 90%".to_string()),
        },
        AnimationSpec {
            leaf: "windowsMove".to_string(),
            enabled: true,
            speed: 3.0,
            bezier: "emphasizedDecel".to_string(),
            style: Some("slide".to_string()),
        },
        AnimationSpec {
            leaf: "workspaces".to_string(),
            enabled: true,
            speed: 7.0,
            bezier: "menu_decel".to_string(),
            style: Some("slide".to_string()),
        },
    ]
}

fn default_layer_rules() -> Vec<LayerRuleSpec> {
    vec![
        LayerRuleSpec {
            namespace: "bar[0-9]*".to_string(),
            blur: Some(true),
            xray: Some(true),
            no_anim: None,
            ignore_alpha: Some(0.6),
        },
        LayerRuleSpec {
            namespace: "launcher".to_string(),
            blur: Some(true),
            xray: Some(true),
            no_anim: None,
            ignore_alpha: Some(0.5),
        },
    ]
}

fn default_window_rules() -> Vec<WindowRuleSpec> {
    vec![
        WindowRuleSpec {
            match_class: None,
            match_title: None,
            match_process: None,
            match_pin: Some(true),
            match_float: None,
            float: None,
            center: None,
            pin: None,
            keep_aspect_ratio: None,
            immediate: None,
            no_shadow: None,
            no_blur: None,
            size: None,
            move_pos: None,
            border_color: Some("rgba(fbba73AA) rgba(fbba7377)".to_string()),
        },
        WindowRuleSpec {
            match_class: None,
            match_title: Some("^([Pp]icture[-\\s]?[Ii]n[-\\s]?[Pp]icture)(.*)$".to_string()),
            match_process: None,
            match_pin: None,
            match_float: None,
            float: Some(true),
            center: None,
            pin: Some(true),
            keep_aspect_ratio: Some(true),
            immediate: None,
            no_shadow: None,
            no_blur: None,
            size: Some((
                "(monitor_w*0.25)".to_string(),
                "(monitor_h*0.25)".to_string(),
            )),
            move_pos: Some((
                "(monitor_w*0.73)".to_string(),
                "(monitor_h*0.72)".to_string(),
            )),
            border_color: None,
        },
        WindowRuleSpec {
            match_class: None,
            match_title: None,
            match_process: None,
            match_pin: None,
            match_float: Some(false),
            float: None,
            center: None,
            pin: None,
            keep_aspect_ratio: None,
            immediate: None,
            no_shadow: Some(true),
            no_blur: None,
            size: None,
            move_pos: None,
            border_color: None,
        },
    ]
}

fn bind_entry(combo: &str, raw_action: &str, description: &str) -> KeybindSpec {
    KeybindSpec {
        combo: combo.to_string(),
        raw_action: raw_action.to_string(),
        compiled: compile_bind_action(raw_action),
        description: Some(description.to_string()),
        locked: false,
        repeating: false,
        release: false,
    }
}

fn default_keybinds() -> Vec<KeybindSpec> {
    vec![
        bind_entry(
            "SUPER + J",
            "hyprwin drawers toggle bar",
            "Shell: Toggle bar",
        ),
        bind_entry(
            "SUPER + A",
            "hyprwin drawers toggle sidebar",
            "Shell: Toggle sidebar",
        ),
        // Replaces Linux CTRL+ALT+Delete (kernel SAS on Windows)
        bind_entry(
            "SUPER + Escape",
            "hyprwin drawers toggle session",
            "Shell: Toggle session menu",
        ),
        bind_entry(
            "SUPER + Slash",
            "hyprwin drawers toggle cheatsheet",
            "Shell: Toggle cheatsheet",
        ),
        bind_entry(
            "SUPER + SHIFT + S",
            "hyprwin picker openClip",
            "Utilities: Screen snip",
        ),
        bind_entry(
            "SUPER + H",
            "hyprwin dispatch minimizetoggle",
            "Window: Minimize / restore",
        ),
        bind_entry(
            "ALT + Tab",
            "hyprwin dispatch cyclenext",
            "Window: Cycle next",
        ),
    ]
}
