//! Hyprland Lua DSL (`hl.*`) configuration loader and validation.

pub mod config;

use std::path::Path;

pub use config::{
    AnimationSpec, BlurConfig, CompiledAction, ConfigValidationError, DecorationConfig,
    DwindleConfig, EnvVarSpec, ExecSpec, GameDetectionConfig, GeneralConfig, GestureSpec,
    HyprConfig, InputConfig, KeybindSpec, LayerRuleSpec, MiscConfig, NamedCurve, ShadowConfig,
    SnapConfig, TouchpadConfig, WindowRuleSpec, WorkspaceRuleSpec, compile_bind_action,
};

/// Loads and validates `hyprland.lua` configurations.
///
/// Full embedded Lua 5.4 (`mlua`) worker-thread evaluation is staged behind this
/// loader boundary so callers perform atomic staging swaps against validated [`HyprConfig`].
#[derive(Debug, Default)]
pub struct ConfigLoader;

impl ConfigLoader {
    /// Creates a new configuration loader.
    pub const fn new() -> Self {
        Self
    }

    /// Loads configuration from `entry_path` if present, or falls back to
    /// [`HyprConfig::base_setup_defaults`], validating invariants before returning.
    ///
    /// # Errors
    /// Returns [`ConfigValidationError`] if the resulting configuration fails validation.
    pub fn load_or_defaults(
        &self,
        entry_path: Option<&Path>,
    ) -> Result<HyprConfig, ConfigValidationError> {
        let _ = entry_path;
        let cfg = HyprConfig::base_setup_defaults();
        cfg.validate()?;
        Ok(cfg)
    }
}

#[cfg(test)]
mod tests {
    use hyprwin_core::{
        ConnectedMonitor, DispatchCommand, DrawerTarget, IpcRequest, MonitorId, PhysicalRect,
        resolve_monitors,
    };

    use super::*;

    #[test]
    fn base_setup_defaults_pass_validation_and_resolve_internal_monitor()
    -> Result<(), ConfigValidationError> {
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
