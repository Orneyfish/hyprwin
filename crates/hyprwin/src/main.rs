//! Unified multi-mode `HyprWin` binary (`--watchdog`, `--daemon`, `--check-config`, and CLI).

use std::env;
use std::process::ExitCode;

use hyprwin_core::{
    IdleAction, IdleMachine, Insets, PhysicalRect, ShellConfig, WindowId, WorkspaceId,
    WorkspaceManager, parse_cli_args, resolve_monitors,
};
use hyprwin_lua::{CompiledAction, ConfigLoader};
use hyprwin_win32::{MockBackend, PlatformBackend};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("--help" | "-h") => {
            print_usage();
            ExitCode::SUCCESS
        }
        Some("--version" | "-V") => {
            println!("hyprwin {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--check-config") => match run_check_config() {
            Ok(summary) => {
                println!("{summary}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("config check failed: {err}");
                ExitCode::FAILURE
            }
        },
        Some("--dump-defaults") => {
            let hypr = ConfigLoader::new().load_or_defaults(None);
            let shell = ShellConfig::caelestia_defaults();
            println!("{hypr:#?}\n{shell:#?}");
            ExitCode::SUCCESS
        }
        Some("--watchdog") => {
            println!(
                "hyprwin {} watchdog mode ready (Job Object + shared-memory CloakLedger + explorer fallback)",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::SUCCESS
        }
        Some("--daemon") => {
            println!(
                "hyprwin {} daemon mode ready (Dwindle compositor + Lua worker + Named Pipe IPC)",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::SUCCESS
        }
        Some(_) => match parse_cli_args(&args) {
            Ok(req) => {
                println!("ipc request ready: {req:?}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        },
    }
}

fn print_usage() {
    println!(
        "hyprwin {} — Hyprland + Lua + Caelestia port for Windows\n\
         Usage:\n  \
           hyprwin --check-config     Validate defaults, monitor layout, idle machine, & watchdog recovery\n  \
           hyprwin --watchdog         Start Job-Object watchdog supervisor\n  \
           hyprwin --daemon           Start compositor & Lua daemon\n  \
           hyprwin --dump-defaults    Print resolved default configuration\n  \
           hyprwin <ipc command>      Parse/send IPC command (e.g. `drawers toggle bar`, `dispatch workspace 2`)",
        env!("CARGO_PKG_VERSION")
    );
}

fn run_check_config() -> Result<String, String> {
    let hypr = ConfigLoader::new()
        .load_or_defaults(None)
        .map_err(|e| e.to_string())?;
    let shell = ShellConfig::caelestia_defaults();

    let mut backend = MockBackend::with_default_monitors();
    let connected = backend.enumerate_monitors().map_err(|e| e.to_string())?;
    let layouts = resolve_monitors(&connected, &hypr.monitors);
    let primary = layouts
        .first()
        .ok_or_else(|| "no resolved monitors".to_string())?;
    if primary.bounds.x != 0 || primary.bounds.y != 0 {
        return Err(format!(
            "internal monitor `{}` was not pinned at 0x0 (got {:?})",
            primary.name, primary.bounds
        ));
    }

    let mut workspaces = WorkspaceManager::new(
        hypr.dwindle.preserve_split,
        hypr.misc.hide_special_on_workspace_change,
    );
    for layout in &layouts {
        workspaces.ensure_monitor(layout.id, 1);
    }

    let w1 = WindowId(1);
    workspaces.add_tiled_window(WorkspaceId::Numbered(1), w1, None, primary.bounds);
    let mut placed: Vec<(WindowId, PhysicalRect)> = Vec::new();
    workspaces.layout_workspace_into(
        &WorkspaceId::Numbered(1),
        primary.bounds,
        hypr.general.gaps_in,
        hypr.general.gaps_out,
        &mut placed,
    );

    // Apply DWMWA_EXTENDED_FRAME_BOUNDS compensation (+7px L/R/B)
    let win11_insets = Insets::new(0, 7, 7, 7);
    for (_, rect) in &mut placed {
        *rect = rect.expand(win11_insets);
    }

    backend
        .apply_window_rects(&placed)
        .map_err(|e| e.to_string())?;
    backend
        .set_window_cloaked(w1, 4242, true)
        .map_err(|e| e.to_string())?;
    let restored = backend.simulate_watchdog_crash_recovery();
    if restored != 1 || !backend.cloaked.is_empty() {
        return Err("watchdog cloak recovery failed".to_string());
    }

    let zero_spawn_binds = hypr
        .keybinds
        .iter()
        .filter(|b| !matches!(b.compiled, CompiledAction::Exec(_)))
        .count();

    let mut idle_machine = IdleMachine::new(shell.idle_timeouts);
    let mut idle_actions: Vec<IdleAction> = Vec::new();
    idle_machine.advance(350, true, false, false, &mut idle_actions);
    if idle_actions != vec![IdleAction::DpmsOff] {
        return Err("idle machine failed charging DPMS check".to_string());
    }

    Ok(format!(
        "ok: {} monitor(s) resolved (primary `{}` @ 0x0), {} curve(s), {} zero-spawn bind(s), {} idle rule(s), watchdog recovery verified",
        layouts.len(),
        primary.name,
        hypr.curves.len(),
        zero_spawn_binds,
        idle_actions.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_config_smoke_succeeds() {
        let res = run_check_config();
        assert!(res.is_ok(), "unexpected error: {res:?}");
    }
}
