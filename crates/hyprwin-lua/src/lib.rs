//! Hyprland Lua DSL (`hl.*`) configuration loader and validation.

pub mod config;
pub mod runtime;

use std::path::Path;
use std::time::Duration;

pub use config::{
    AnimationSpec, BlurConfig, CompiledAction, ConfigValidationError, DecorationConfig,
    DwindleConfig, EnvVarSpec, ExecSpec, GameDetectionConfig, GeneralConfig, GestureSpec,
    HyprConfig, InputConfig, KeybindSpec, LayerRuleSpec, MiscConfig, NamedCurve, ShadowConfig,
    SnapConfig, TouchpadConfig, WindowRuleSpec, WorkspaceRuleSpec, compile_bind_action,
};
pub use runtime::{ConfigLoadError, DEFAULT_EVAL_TIMEOUT, LUA_MEMORY_LIMIT_BYTES};

/// Loads and validates `hyprland.lua` configurations.
///
/// Evaluates Lua 5.4 scripts inside an isolated staging `mlua::Lua` VM with a
/// `16 MiB` heap limit and instruction-hook wall-clock timeout before validating
/// and returning [`HyprConfig`].
#[derive(Debug, Default)]
pub struct ConfigLoader;

impl ConfigLoader {
    /// Creates a new configuration loader.
    pub const fn new() -> Self {
        Self
    }

    /// Evaluates a Lua configuration string in an isolated staging VM with the
    /// specified wall-clock `timeout`, validating invariants before returning.
    ///
    /// # Errors
    /// Returns [`ConfigLoadError`] if Lua evaluation fails, exceeds `timeout`,
    /// hits the `16 MiB` memory cap, or produces an invalid [`HyprConfig`].
    pub fn load_from_str(
        &self,
        source: &str,
        timeout: Duration,
    ) -> Result<HyprConfig, ConfigLoadError> {
        runtime::evaluate_lua_str(source, None, None, timeout)
    }

    /// Reads and evaluates a Lua configuration file at `path` using
    /// [`DEFAULT_EVAL_TIMEOUT`], validating invariants before returning.
    ///
    /// # Errors
    /// Returns [`ConfigLoadError`] if reading `path` fails, Lua evaluation fails
    /// or times out, or the resulting [`HyprConfig`] fails validation.
    pub fn load_from_file(&self, path: &Path) -> Result<HyprConfig, ConfigLoadError> {
        let source = std::fs::read_to_string(path)?;
        let chunk_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| format!("@{n}"));
        runtime::evaluate_lua_str(
            &source,
            chunk_name.as_deref(),
            path.parent(),
            DEFAULT_EVAL_TIMEOUT,
        )
    }

    /// Loads configuration from `entry_path` when it exists, or falls back to
    /// [`HyprConfig::base_setup_defaults`], validating invariants before returning.
    ///
    /// # Errors
    /// Returns [`ConfigLoadError`] if evaluating `entry_path` fails or if the
    /// resulting [`HyprConfig`] fails validation.
    pub fn load_or_defaults(
        &self,
        entry_path: Option<&Path>,
    ) -> Result<HyprConfig, ConfigLoadError> {
        if let Some(path) = entry_path
            && path.exists()
        {
            return self.load_from_file(path);
        }
        let cfg = HyprConfig::base_setup_defaults();
        cfg.validate()?;
        Ok(cfg)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use hyprwin_core::{
        ConnectedMonitor, CubicBezier, DispatchCommand, DrawerTarget, IpcRequest, MonitorId,
        MonitorModeRule, MonitorPositionRule, PhysicalRect, Rgba, resolve_monitors,
    };

    use super::*;

    const BASE_HYPRLAND_LUA: &str = include_str!("../../../configs/base/hyprland.lua");

    fn find_bind<'a>(cfg: &'a HyprConfig, combo: &str) -> Option<&'a KeybindSpec> {
        cfg.keybinds.iter().find(|b| b.combo == combo)
    }

    #[test]
    fn base_setup_defaults_pass_validation_and_resolve_internal_monitor()
    -> Result<(), ConfigLoadError> {
        let loader = ConfigLoader::new();
        let cfg = loader.load_or_defaults(None)?;
        assert_eq!(cfg.general.gaps_in, 4);
        assert_eq!(cfg.general.gaps_out, 5);
        assert_eq!(cfg.decoration.rounding, 18);
        assert!(!cfg.input.touchpad.clickfinger_behavior);
        assert_eq!(cfg.curves.len(), 9);
        assert!(!cfg.keybinds.iter().any(|b| b.combo.contains("Delete")));

        // Verify reversed monitor order still pins internal display at 0x0
        let connected = vec![
            ConnectedMonitor {
                id: MonitorId(20),
                name: "DP-1".to_string(),
                is_internal: false,
                width: 2560,
                height: 1440,
                refresh_mhz: 165_000,
                dpi_scale: 1.0,
            },
            ConnectedMonitor {
                id: MonitorId(10),
                name: "BOE 0x0A69".to_string(),
                is_internal: true,
                width: 1920,
                height: 1200,
                refresh_mhz: 165_000,
                dpi_scale: 1.25,
            },
        ];
        let resolved = resolve_monitors(&connected, &cfg.monitors);
        assert_eq!(resolved[0].id, MonitorId(10));
        assert_eq!(resolved[0].bounds, PhysicalRect::new(0, 0, 1920, 1200));
        assert_eq!(resolved[1].id, MonitorId(20));
        assert_eq!(resolved[1].bounds, PhysicalRect::new(1920, 0, 2560, 1440));
        Ok(())
    }

    #[test]
    fn evaluates_base_hyprland_lua_end_to_end() -> Result<(), ConfigLoadError> {
        let loader = ConfigLoader::new();
        let cfg = loader.load_from_str(BASE_HYPRLAND_LUA, DEFAULT_EVAL_TIMEOUT)?;

        // Monitors: internal pinned at 0x0 + wildcard auto-right
        assert_eq!(cfg.monitors.len(), 2);
        assert_eq!(cfg.monitors[0].output, "internal");
        assert_eq!(cfg.monitors[0].mode, MonitorModeRule::Preferred);
        assert_eq!(
            cfg.monitors[0].position,
            MonitorPositionRule::Fixed { x: 0, y: 0 }
        );
        assert_eq!(cfg.monitors[1].output, "");
        assert_eq!(cfg.monitors[1].mode, MonitorModeRule::HighRes);
        assert_eq!(cfg.monitors[1].position, MonitorPositionRule::AutoRight);

        // Gestures & deep-merged hl.config
        assert_eq!(cfg.gestures.len(), 5);
        assert_eq!(cfg.general.gaps_in, 4);
        assert_eq!(cfg.general.gaps_out, 5);
        assert_eq!(cfg.general.active_border, Rgba::new(0x50, 0x45, 0x3a, 0x77));
        assert_eq!(
            cfg.general.inactive_border,
            Rgba::new(0x21, 0x1a, 0x14, 0x33)
        );
        assert_eq!(cfg.decoration.rounding, 18);
        assert_eq!(cfg.decoration.shadow.offset, (0, 2));
        assert_eq!(cfg.input.repeat_delay_ms, 250);
        assert_eq!(cfg.input.repeat_rate_hz, 35);
        assert!(!cfg.input.touchpad.clickfinger_behavior);
        assert!(cfg.misc.hide_special_on_workspace_change);

        // 9 curves & 4 animations
        assert_eq!(cfg.curves.len(), 9);
        assert_eq!(cfg.curves[0].name, "expressiveFastSpatial");
        assert_eq!(cfg.curves[0].bezier, CubicBezier::EXPRESSIVE_FAST_SPATIAL);
        assert_eq!(cfg.animations.len(), 4);
        assert_eq!(cfg.animations[0].leaf, "windowsIn");
        assert_eq!(cfg.animations[0].style.as_deref(), Some("popin 80%"));

        // Window rules (including integer 0/1 match flags) & workspace rule
        assert_eq!(cfg.window_rules.len(), 3);
        assert_eq!(cfg.window_rules[0].match_pin, Some(true));
        assert_eq!(cfg.window_rules[1].match_float, Some(false));
        assert_eq!(cfg.window_rules[1].no_shadow, Some(true));
        assert_eq!(cfg.window_rules[2].float, Some(true));
        assert_eq!(cfg.window_rules[2].pin, Some(true));
        assert_eq!(
            cfg.window_rules[2].size,
            Some((
                "(monitor_w*0.25)".to_string(),
                "(monitor_h*0.25)".to_string()
            ))
        );
        assert_eq!(cfg.workspace_rules.len(), 1);
        assert_eq!(cfg.workspace_rules[0].workspace, "special:special");
        assert_eq!(cfg.workspace_rules[0].gaps_out, Some(30));

        // Zero-spawn CompiledAction keybinds
        assert_eq!(cfg.keybinds.len(), 7);
        let super_j = find_bind(&cfg, "SUPER + J");
        assert_eq!(
            super_j.map(|b| &b.compiled),
            Some(&CompiledAction::ShellIpc(IpcRequest::ToggleDrawer(
                DrawerTarget::Bar
            )))
        );
        let super_esc = find_bind(&cfg, "SUPER + Escape");
        assert_eq!(
            super_esc.map(|b| &b.compiled),
            Some(&CompiledAction::ShellIpc(IpcRequest::ToggleDrawer(
                DrawerTarget::Session
            )))
        );
        let alt_tab = find_bind(&cfg, "ALT + Tab");
        assert_eq!(
            alt_tab.map(|b| &b.compiled),
            Some(&CompiledAction::InternalDispatch(
                DispatchCommand::CycleNextWindow
            ))
        );
        let super_h = find_bind(&cfg, "SUPER + H");
        assert_eq!(
            super_h.map(|b| &b.compiled),
            Some(&CompiledAction::InternalDispatch(
                DispatchCommand::MinimizeToggle
            ))
        );
        Ok(())
    }

    #[test]
    fn infinite_loop_aborts_via_timeout_without_hanging() {
        let loader = ConfigLoader::new();
        let err = loader.load_from_str("while true do end", Duration::from_millis(30));
        assert_eq!(err, Err(ConfigLoadError::Timeout));

        // Ensure pcall cannot swallow the timeout hook
        let pcall_err = loader.load_from_str(
            "pcall(function() while true do end end)",
            Duration::from_millis(30),
        );
        assert_eq!(pcall_err, Err(ConfigLoadError::Timeout));
    }

    #[test]
    fn syntax_errors_return_config_load_error_cleanly() {
        let loader = ConfigLoader::new();
        let err = loader.load_from_str("hl.monitor({ output = ", DEFAULT_EVAL_TIMEOUT);
        assert!(matches!(err, Err(ConfigLoadError::Lua(_))));
    }

    #[test]
    fn supports_rules_env_exec_and_gestures() -> Result<(), ConfigLoadError> {
        let script = r#"
            hl.monitor({ output = "DP-1", mode = "preferred", position = "1920x0", scale = 1.5 })
            hl.monitor({ output = "", mode = "highres", position = "auto", scale = 1.0 })
            hl.env("HYPRCURSOR_SIZE", 24)
            hl.exec_once("wezterm.exe")
            hl.exec("hyprwin-shell.exe")
            hl.layer_rule({ match = { namespace = "bar[0-9]*" }, blur = true, xray = 1, no_anim = false, ignore_alpha = 0.6 })
            hl.window_rule({ match = { class = "rog", process = "ghelper.exe", pin = false, float = true }, center = true, immediate = false, no_blur = 1 })
            hl.gesture({ fingers = 4, direction = "down", action = function() end })
        "#;

        let loader = ConfigLoader::new();
        let cfg = loader.load_from_str(script, DEFAULT_EVAL_TIMEOUT)?;

        assert_eq!(
            cfg.monitors[0].position,
            MonitorPositionRule::Fixed { x: 1920, y: 0 }
        );
        assert_eq!(cfg.monitors[1].position, MonitorPositionRule::AutoRight);
        assert_eq!(
            cfg.env,
            vec![EnvVarSpec {
                key: "HYPRCURSOR_SIZE".to_string(),
                value: "24".to_string(),
            }]
        );
        assert_eq!(
            cfg.execs,
            vec![
                ExecSpec {
                    command: "wezterm.exe".to_string(),
                    once: true,
                },
                ExecSpec {
                    command: "hyprwin-shell.exe".to_string(),
                    once: false,
                },
            ]
        );
        assert_eq!(cfg.layer_rules.len(), 1);
        assert_eq!(cfg.layer_rules[0].namespace, "bar[0-9]*");
        assert_eq!(cfg.layer_rules[0].xray, Some(true));
        assert_eq!(cfg.layer_rules[0].ignore_alpha, Some(0.6));

        assert_eq!(cfg.window_rules[0].match_pin, Some(false));
        assert_eq!(cfg.window_rules[0].match_float, Some(true));
        assert_eq!(cfg.window_rules[0].no_blur, Some(true));
        assert_eq!(cfg.gestures[0].action, "lua:callback:1");
        Ok(())
    }

    #[test]
    fn supports_dsp_and_callback_binds() -> Result<(), ConfigLoadError> {
        let script = r#"
            hl.monitor({ output = "internal", mode = "preferred", position = "0x0", scale = 1.0 })
            hl.bind("SUPER + Return", hl.dsp.exec_cmd("wezterm.exe"), { description = "Terminal", repeating = true })
            hl.bind("SUPER + Space", hl.dsp.global("caelestia:launcher"), { locked = true })
            hl.bind("SUPER + 2", hl.dsp.workspace(2), { release = true })
            hl.bind("SUPER + S", hl.dsp.workspace("special:magic"))
            hl.bind("SUPER + F", hl.dsp.window.toggle_floating())
            hl.bind("SUPER + M", hl.dsp.window.fullscreen())
            hl.bind("SUPER + T", hl.dsp.window.toggle_split())
            hl.bind("SUPER + L", function() return 42 end, { description = "Lua callback" })
            hl.bind("SUPER + R", "hyprwin reload")
        "#;

        let loader = ConfigLoader::new();
        let cfg = loader.load_from_str(script, DEFAULT_EVAL_TIMEOUT)?;

        assert_eq!(
            find_bind(&cfg, "SUPER + Return").map(|b| (&b.compiled, b.repeating)),
            Some((&CompiledAction::Exec("wezterm.exe".to_string()), true))
        );
        assert_eq!(
            find_bind(&cfg, "SUPER + Space").map(|b| (&b.compiled, b.locked)),
            Some((
                &CompiledAction::Exec("global:caelestia:launcher".to_string()),
                true
            ))
        );
        assert_eq!(
            find_bind(&cfg, "SUPER + 2").map(|b| (&b.compiled, b.release)),
            Some((
                &CompiledAction::InternalDispatch(DispatchCommand::FocusWorkspace(2)),
                true
            ))
        );
        assert_eq!(
            find_bind(&cfg, "SUPER + S").map(|b| &b.compiled),
            Some(&CompiledAction::InternalDispatch(
                DispatchCommand::ToggleSpecialWorkspace("magic".to_string())
            ))
        );
        assert_eq!(
            find_bind(&cfg, "SUPER + F").map(|b| &b.compiled),
            Some(&CompiledAction::InternalDispatch(
                DispatchCommand::ToggleFloating
            ))
        );
        assert_eq!(
            find_bind(&cfg, "SUPER + M").map(|b| &b.compiled),
            Some(&CompiledAction::InternalDispatch(
                DispatchCommand::ToggleFullscreen
            ))
        );
        assert_eq!(
            find_bind(&cfg, "SUPER + T").map(|b| &b.compiled),
            Some(&CompiledAction::InternalDispatch(
                DispatchCommand::ToggleSplit
            ))
        );
        assert_eq!(
            find_bind(&cfg, "SUPER + L").map(|b| &b.compiled),
            Some(&CompiledAction::LuaCallback(1))
        );
        assert_eq!(
            find_bind(&cfg, "SUPER + R").map(|b| &b.compiled),
            Some(&CompiledAction::InternalDispatch(
                DispatchCommand::ReloadConfig
            ))
        );
        Ok(())
    }

    #[test]
    fn memory_limit_rejects_unbounded_allocation() {
        let loader = ConfigLoader::new();
        let script = r#"
            local t = {}
            local chunk = string.rep("x", 1024 * 1024)
            for i = 1, 32 do
                t[i] = chunk .. tostring(i)
            end
        "#;
        let err = loader.load_from_str(script, DEFAULT_EVAL_TIMEOUT);
        assert!(matches!(err, Err(ConfigLoadError::Lua(_))));
    }

    #[test]
    fn load_or_defaults_evaluates_existing_file_and_falls_back_when_missing()
    -> Result<(), ConfigLoadError> {
        let loader = ConfigLoader::new();
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("hyprwin_lua_test_{unique}"));
        std::fs::create_dir_all(&dir)?;

        let missing = dir.join("does_not_exist.lua");
        let fallback_cfg = loader.load_or_defaults(Some(&missing))?;
        assert_eq!(fallback_cfg, HyprConfig::base_setup_defaults());

        let file_path = dir.join("hyprland.lua");
        std::fs::write(
            &file_path,
            r#"
            hl.monitor({ output = "internal", mode = "preferred", position = "0x0", scale = 1.0 })
            hl.config({ general = { gaps_in = 12 } })
        "#,
        )?;
        let file_cfg = loader.load_or_defaults(Some(&file_path))?;
        assert_eq!(file_cfg.general.gaps_in, 12);
        assert_eq!(file_cfg.monitors.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn peephole_optimizer_compiles_ipc_commands_without_process_spawn() {
        assert_eq!(
            compile_bind_action("hyprwin drawers toggle bar"),
            CompiledAction::ShellIpc(IpcRequest::ToggleDrawer(DrawerTarget::Bar))
        );
        assert_eq!(
            compile_bind_action("qs -c caelestia ipc call drawers toggle sidebar"),
            CompiledAction::ShellIpc(IpcRequest::ToggleDrawer(DrawerTarget::Sidebar))
        );
        assert_eq!(
            compile_bind_action("hyprwin dispatch cyclenext"),
            CompiledAction::InternalDispatch(DispatchCommand::CycleNextWindow)
        );
        assert_eq!(
            compile_bind_action("wezterm.exe"),
            CompiledAction::Exec("wezterm.exe".to_string())
        );
    }

    #[test]
    fn invalid_zoom_factor_is_rejected() {
        let mut cfg = HyprConfig::base_setup_defaults();
        cfg.misc.zoom_factor = 4.5;
        assert_eq!(
            cfg.validate(),
            Err(ConfigValidationError::InvalidZoomFactor)
        );
    }
}
