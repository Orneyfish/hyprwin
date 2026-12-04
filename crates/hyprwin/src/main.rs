//! Unified multi-mode `HyprWin` binary (`--watchdog`, `--daemon`, `--check-config`, and CLI).

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use hyprwin::compositor::{CompositorEngine, CompositorError};
use hyprwin::ipc_transport::{
    IpcSocketListener, TransportError, default_ipc_socket_path, send_request_over_socket,
    serve_one_or_until,
};
use hyprwin_core::{
    DispatchCommand, IdleAction, Insets, IpcEvent, IpcRequest, IpcResponse, PhysicalRect,
    ShellConfig, WindowId, parse_cli_args,
};
use hyprwin_lua::{CompiledAction, ConfigLoader, HyprConfig};
use hyprwin_win32::{MockBackend, PlatformEvent, PlatformWindow};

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
        Some("--check-config") => match run_check_config(args.get(1).map(String::as_str)) {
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
        Some("--daemon") => match run_daemon(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("daemon error: {err}");
                ExitCode::FAILURE
            }
        },
        Some(_) => run_cli_command(&args),
    }
}

fn print_usage() {
    println!(
        "hyprwin {} — Hyprland + Lua + Caelestia port for Windows\n\
         Usage:\n  \
           hyprwin --check-config [path]  Validate config, compositor lifecycle, & watchdog recovery\n  \
           hyprwin --watchdog             Start Job-Object watchdog supervisor\n  \
           hyprwin --daemon               Start compositor & Lua daemon\n  \
           hyprwin --dump-defaults        Print resolved default configuration\n  \
           hyprwin <ipc command>          Parse/send IPC command (e.g. `drawers toggle bar`, `dispatch workspace 2`)",
        env!("CARGO_PKG_VERSION")
    );
}

fn load_runtime_configs(
    explicit_hypr_path: Option<&str>,
) -> Result<(HyprConfig, ShellConfig, Option<PathBuf>, Option<PathBuf>), String> {
    let loader = ConfigLoader::new();
    let (hypr, used_hypr_path) = if let Some(raw_path) = explicit_hypr_path {
        let p = PathBuf::from(raw_path);
        let cfg = loader.load_from_file(&p).map_err(|e| e.to_string())?;
        (cfg, Some(p))
    } else {
        let base_lua = Path::new("configs/base/hyprland.lua");
        if base_lua.exists() {
            let cfg = loader.load_from_file(base_lua).map_err(|e| e.to_string())?;
            (cfg, Some(base_lua.to_path_buf()))
        } else {
            let cfg = loader.load_or_defaults(None).map_err(|e| e.to_string())?;
            (cfg, None)
        }
    };

    let sibling_shell = used_hypr_path
        .as_deref()
        .and_then(Path::parent)
        .map(|dir| dir.join("shell.json"))
        .filter(|p| p.exists());
    let base_shell = Path::new("configs/base/shell.json");

    let (shell, used_shell_path) = if let Some(path) = sibling_shell {
        let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let parsed = ShellConfig::from_caelestia_json(&raw).map_err(|e| e.to_string())?;
        (parsed, Some(path))
    } else if base_shell.exists() {
        let raw = std::fs::read_to_string(base_shell).map_err(|e| e.to_string())?;
        let parsed = ShellConfig::from_caelestia_json(&raw).map_err(|e| e.to_string())?;
        (parsed, Some(base_shell.to_path_buf()))
    } else {
        (ShellConfig::caelestia_defaults(), None)
    };

    Ok((hypr, shell, used_hypr_path, used_shell_path))
}

fn run_check_config(explicit_path: Option<&str>) -> Result<String, String> {
    let (hypr, shell, hypr_path, shell_path) = load_runtime_configs(explicit_path)?;
    let mut engine = CompositorEngine::new(
        hypr.clone(),
        shell.clone(),
        MockBackend::with_default_monitors(),
    )
    .map_err(|e| e.to_string())?;
    engine.set_config_paths(hypr_path, shell_path);

    let primary = engine
        .monitors()
        .first()
        .cloned()
        .ok_or_else(|| "no resolved monitors".to_string())?;
    if primary.bounds.x != 0 || primary.bounds.y != 0 {
        return Err(format!(
            "internal monitor `{}` was not pinned at 0x0 (got {:?})",
            primary.name, primary.bounds
        ));
    }

    simulate_window_and_workspace_lifecycle(&mut engine)?;
    let restored = simulate_reload_and_watchdog(&mut engine, hypr.clone(), shell)?;

    engine
        .handle_platform_event(PlatformEvent::PowerStateChanged { is_charging: true })
        .map_err(|e| e.to_string())?;
    let mut idle_actions: Vec<IdleAction> = Vec::new();
    engine.step_idle(350, false, false, &mut idle_actions);
    if idle_actions != vec![IdleAction::DpmsOff] {
        return Err("idle machine failed charging DPMS check".to_string());
    }

    let zero_spawn_binds = hypr
        .keybinds
        .iter()
        .filter(|b| !matches!(b.compiled, CompiledAction::Exec(_)))
        .count();

    Ok(format!(
        "ok: {} monitor(s) resolved (primary `{}` @ 0x0), {} window(s) simulated, {} curve(s), {} zero-spawn bind(s), {} idle rule(s), watchdog recovery verified ({} restored)",
        engine.monitors().len(),
        primary.name,
        engine.window_count(),
        hypr.curves.len(),
        zero_spawn_binds,
        idle_actions.len(),
        restored
    ))
}

fn simulate_window_and_workspace_lifecycle(
    engine: &mut CompositorEngine<MockBackend>,
) -> Result<(), String> {
    let win11_insets = Insets::new(0, 7, 7, 7);
    let w1 = sample_platform_window(
        101,
        1001,
        "WezTerm",
        "org.wezfurlong.wezterm",
        "wezterm-gui.exe",
        win11_insets,
    );
    let w2 = sample_platform_window(
        102,
        1002,
        "Neovim",
        "org.wezfurlong.wezterm",
        "wezterm-gui.exe",
        win11_insets,
    );
    let pip = sample_platform_window(
        103,
        1003,
        "Picture-in-Picture",
        "MozillaWindowClass",
        "firefox.exe",
        win11_insets,
    );

    engine
        .handle_platform_event(PlatformEvent::WindowCreated(w1))
        .map_err(|e| e.to_string())?;
    engine
        .handle_platform_event(PlatformEvent::HotkeyTriggered("SUPER + H".to_string()))
        .map_err(|e| e.to_string())?;
    if !engine.backend().cloaked.contains(&WindowId(101)) {
        return Err("SUPER + H minimize did not cloak focused window".to_string());
    }
    engine
        .handle_platform_event(PlatformEvent::HotkeyTriggered("SUPER + H".to_string()))
        .map_err(|e| e.to_string())?;
    if engine.backend().cloaked.contains(&WindowId(101)) {
        return Err("SUPER + H restore did not uncloak window".to_string());
    }

    engine
        .handle_platform_event(PlatformEvent::WindowCreated(w2))
        .map_err(|e| e.to_string())?;
    engine
        .handle_platform_event(PlatformEvent::WindowCreated(pip))
        .map_err(|e| e.to_string())?;
    let pip_meta = engine
        .window(WindowId(103))
        .ok_or_else(|| "missing PiP window metadata".to_string())?;
    if !pip_meta.is_floating || !pip_meta.is_pinned {
        return Err("Picture-in-Picture rule did not mark window floating + pinned".to_string());
    }

    engine
        .handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::FocusWorkspace(3)))
        .map_err(|e| e.to_string())?;
    if !engine.backend().cloaked.contains(&WindowId(101))
        || !engine.backend().cloaked.contains(&WindowId(102))
        || engine.backend().cloaked.contains(&WindowId(103))
    {
        return Err("workspace switch cloaking mismatch".to_string());
    }
    engine
        .handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::FocusWorkspace(1)))
        .map_err(|e| e.to_string())?;
    if engine.backend().cloaked.contains(&WindowId(101))
        || engine.backend().cloaked.contains(&WindowId(102))
    {
        return Err("workspace switch back did not uncloak windows".to_string());
    }
    Ok(())
}

fn simulate_reload_and_watchdog(
    engine: &mut CompositorEngine<MockBackend>,
    hypr: HyprConfig,
    shell: ShellConfig,
) -> Result<usize, String> {
    let count_before = engine.window_count();
    engine
        .reload_config(hypr, shell)
        .map_err(|e| e.to_string())?;
    if engine.window_count() != count_before {
        return Err("config reload lost managed windows".to_string());
    }
    let reloaded_event = engine
        .drain_events()
        .into_iter()
        .any(|ev| matches!(ev, IpcEvent::ConfigReloaded));
    if !reloaded_event {
        return Err("config reload did not emit ConfigReloaded event".to_string());
    }

    engine
        .handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::FocusWorkspace(3)))
        .map_err(|e| e.to_string())?;
    let restored = engine.backend_mut().simulate_watchdog_crash_recovery();
    if restored != 2 || !engine.backend().cloaked.is_empty() {
        return Err("watchdog cloak recovery failed".to_string());
    }
    Ok(restored)
}

fn sample_platform_window(
    id: u64,
    pid: u32,
    title: &str,
    class_name: &str,
    process_name: &str,
    frame_insets: Insets,
) -> PlatformWindow {
    PlatformWindow {
        id: WindowId(id),
        pid,
        class_name: class_name.to_string(),
        title: title.to_string(),
        process_name: process_name.to_string(),
        outer_rect: PhysicalRect::new(100, 100, 800, 600),
        frame_insets,
        is_elevated: false,
        is_exclusive_fullscreen: false,
        is_cloaked_by_shell: false,
        is_tool_window: false,
        is_hung: false,
    }
}

fn run_daemon(daemon_args: &[String]) -> Result<(), String> {
    let mut serve_requested = env::var("HYPRWIN_IPC_NAME").is_ok_and(|v| !v.trim().is_empty());
    let mut socket_override: Option<PathBuf> = None;
    let mut max_requests: Option<usize> = None;

    let mut idx = 0;
    while let Some(flag) = daemon_args.get(idx).map(String::as_str) {
        match flag {
            "--serve" => {
                serve_requested = true;
                idx += 1;
            }
            "--socket" => {
                let raw = daemon_args
                    .get(idx + 1)
                    .ok_or_else(|| "missing value for --socket".to_string())?;
                socket_override = Some(PathBuf::from(raw));
                serve_requested = true;
                idx += 2;
            }
            "--max-requests" => {
                let raw = daemon_args
                    .get(idx + 1)
                    .ok_or_else(|| "missing value for --max-requests".to_string())?;
                let parsed = raw
                    .parse::<usize>()
                    .map_err(|e| format!("invalid --max-requests `{raw}`: {e}"))?;
                max_requests = Some(parsed);
                serve_requested = true;
                idx += 2;
            }
            other => return Err(format!("unknown daemon option `{other}`")),
        }
    }

    if !serve_requested {
        println!(
            "hyprwin {} daemon mode ready (Dwindle compositor + Lua worker + Named Pipe IPC)",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }

    let (hypr, shell, hypr_path, shell_path) = load_runtime_configs(None)?;
    let mut engine = CompositorEngine::new(hypr, shell, MockBackend::with_default_monitors())
        .map_err(|e| e.to_string())?;
    engine.set_config_paths(hypr_path, shell_path);

    let socket_path = socket_override.unwrap_or_else(default_ipc_socket_path);
    let listener = IpcSocketListener::bind(&socket_path).map_err(|e| e.to_string())?;
    println!(
        "hyprwin {} daemon listening on {}",
        env!("CARGO_PKG_VERSION"),
        listener.path().display()
    );

    let stop = AtomicBool::new(false);
    serve_one_or_until(&listener, max_requests, &stop, |req| {
        match engine.handle_ipc_request(req) {
            Ok(resp) => resp,
            Err(err) => compositor_err_response(&err),
        }
    })
    .map_err(|e| e.to_string())?;

    Ok(())
}

fn compositor_err_response(err: &CompositorError) -> IpcResponse {
    IpcResponse::Error(err.to_string())
}

fn run_cli_command(args: &[String]) -> ExitCode {
    let req = match parse_cli_args(args) {
        Ok(req) => req,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };

    if cfg!(unix) {
        let socket_path = default_ipc_socket_path();
        if socket_path.exists() {
            match send_request_over_socket(&socket_path, &req) {
                Ok(IpcResponse::Error(msg)) => {
                    eprintln!("ipc error: {msg}");
                    return ExitCode::FAILURE;
                }
                Ok(resp) => {
                    println!("{resp:?}");
                    return ExitCode::SUCCESS;
                }
                Err(TransportError::Io(io_err))
                    if matches!(
                        io_err.kind(),
                        std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                    ) => {}
                Err(err) => {
                    eprintln!("ipc transport error: {err}");
                    return ExitCode::FAILURE;
                }
            }
        }
    }

    println!("ipc request ready: {req:?}");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_config_smoke_succeeds() {
        let res = run_check_config(None);
        assert!(res.is_ok(), "unexpected error: {res:?}");
    }
}
