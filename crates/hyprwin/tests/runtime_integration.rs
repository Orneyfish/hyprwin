//! End-to-end integration tests for [`CompositorEngine`] and local Unix-socket IPC transport.

use hyprwin::compositor::{CompositorEngine, CompositorError};
use hyprwin_core::{
    ConnectedMonitor, DispatchCommand, IdleAction, Insets, IpcEvent, IpcRequest, IpcResponse,
    MonitorId, PhysicalRect, ShellConfig, WindowId, WorkspaceId,
};
use hyprwin_lua::{ConfigLoader, DEFAULT_EVAL_TIMEOUT, HyprConfig};
use hyprwin_win32::{MockBackend, PlatformEvent, PlatformWindow};

const BASE_HYPRLAND_LUA: &str = include_str!("../../../configs/base/hyprland.lua");
const BASE_SHELL_JSON: &str = include_str!("../../../configs/base/shell.json");

fn make_window(
    id: u64,
    pid: u32,
    title: &str,
    class_name: &str,
    process_name: &str,
) -> PlatformWindow {
    PlatformWindow {
        id: WindowId(id),
        pid,
        class_name: class_name.to_string(),
        title: title.to_string(),
        process_name: process_name.to_string(),
        outer_rect: PhysicalRect::new(100, 100, 800, 600),
        frame_insets: Insets::new(0, 7, 7, 7),
        is_elevated: false,
        is_exclusive_fullscreen: false,
        is_cloaked_by_shell: false,
        is_tool_window: false,
        is_hung: false,
    }
}

fn load_base_configs() -> Result<(HyprConfig, ShellConfig), CompositorError> {
    let hypr = ConfigLoader::new().load_from_str(BASE_HYPRLAND_LUA, DEFAULT_EVAL_TIMEOUT)?;
    let shell = ShellConfig::from_caelestia_json(BASE_SHELL_JSON)?;
    Ok((hypr, shell))
}

#[test]
fn lifecycle_multi_monitor_pip_geom_expr_and_workspace_cloaking() -> Result<(), CompositorError> {
    let (hypr, shell) = load_base_configs()?;
    let mut engine = CompositorEngine::new(hypr, shell, MockBackend::with_default_monitors())?;

    // Primary internal display (1920x1200) pinned at 0x0, external DP-1 (2560x1440) auto-right at 1920x0
    assert_eq!(engine.monitors().len(), 2);
    assert_eq!(engine.monitors()[0].id, MonitorId(1));
    assert_eq!(
        engine.monitors()[0].bounds,
        PhysicalRect::new(0, 0, 1920, 1200)
    );
    assert_eq!(engine.monitors()[1].id, MonitorId(2));
    assert_eq!(
        engine.monitors()[1].bounds,
        PhysicalRect::new(1920, 0, 2560, 1440)
    );
    assert_eq!(engine.workspaces().active_workspace(MonitorId(1)), 1);
    assert_eq!(engine.workspaces().active_workspace(MonitorId(2)), 2);

    // Create tiled window + Picture-in-Picture window on workspace 1
    engine.handle_platform_event(PlatformEvent::WindowCreated(make_window(
        10,
        2001,
        "WezTerm",
        "org.wezfurlong.wezterm",
        "wezterm-gui.exe",
    )))?;
    engine.handle_platform_event(PlatformEvent::WindowCreated(make_window(
        11,
        2002,
        "Picture-in-Picture",
        "MozillaWindowClass",
        "firefox.exe",
    )))?;

    let pip = engine
        .window(WindowId(11))
        .ok_or(CompositorError::Platform(
            hyprwin_win32::PlatformError::WindowNotFound(WindowId(11)),
        ))?;
    assert!(pip.is_floating);
    assert!(pip.is_pinned);
    // eval_geom_expr on 1920x1200:
    // size = (1920*0.25 = 480, 1200*0.25 = 300), move = (1920*0.73 = 1402, 1200*0.72 = 864)
    assert_eq!(pip.floating_rect, PhysicalRect::new(1402, 864, 480, 300));
    // Applied to backend expanded by Win11 frame insets (0, 7, 7, 7)
    assert_eq!(
        engine.backend().rects.get(&WindowId(11)),
        Some(&PhysicalRect::new(1395, 864, 494, 307))
    );

    // Switch primary monitor to workspace 3: tiled ws1 window is cloaked, pinned PiP stays uncloaked
    let resp =
        engine.handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::FocusWorkspace(3)))?;
    assert_eq!(resp, IpcResponse::Ack("focused workspace 3".to_string()));
    assert!(engine.backend().cloaked.contains(&WindowId(10)));
    assert!(!engine.backend().cloaked.contains(&WindowId(11)));
    assert!(engine.drain_events().into_iter().any(|e| matches!(
        e,
        IpcEvent::WorkspaceChanged {
            monitor: MonitorId(1),
            workspace: 3
        }
    )));

    // Switch primary monitor back to workspace 1: tiled window uncloaks
    engine.handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::FocusWorkspace(1)))?;
    assert!(!engine.backend().cloaked.contains(&WindowId(10)));

    // Hotplug a third monitor via DisplayChanged
    engine.backend_mut().monitors.push(ConnectedMonitor {
        id: MonitorId(3),
        name: "HDMI-A-1".to_string(),
        is_internal: false,
        width: 1920,
        height: 1080,
        refresh_mhz: 60_000,
        dpi_scale: 1.0,
    });
    engine.handle_platform_event(PlatformEvent::DisplayChanged)?;
    assert_eq!(engine.monitors().len(), 3);
    assert_eq!(
        engine.monitors()[2].bounds,
        PhysicalRect::new(1920 + 2560, 0, 1920, 1080)
    );
    Ok(())
}

#[test]
fn minimize_toggle_stack_reload_preserving_windows_and_shutdown_uncloak_all()
-> Result<(), CompositorError> {
    let (mut hypr, shell) = load_base_configs()?;
    let mut engine = CompositorEngine::new(
        hypr.clone(),
        shell.clone(),
        MockBackend::with_default_monitors(),
    )?;

    engine.handle_platform_event(PlatformEvent::WindowCreated(make_window(
        201,
        3001,
        "Terminal",
        "WezTerm",
        "wezterm-gui.exe",
    )))?;
    engine.handle_platform_event(PlatformEvent::WindowCreated(make_window(
        202, 3002, "Editor", "Code", "code.exe",
    )))?;

    // Focus 202 and minimize via SUPER + H hotkey
    assert_eq!(engine.focused_window(), Some(WindowId(202)));
    engine.handle_platform_event(PlatformEvent::HotkeyTriggered("SUPER + H".to_string()))?;
    assert!(engine.backend().cloaked.contains(&WindowId(202)));
    assert_eq!(engine.minimize_stack(), &[WindowId(202)]);
    assert_eq!(engine.focused_window(), Some(WindowId(201)));

    // Minimize 201 as well -> stack now holds [202, 201], no focused window left
    engine.handle_platform_event(PlatformEvent::HotkeyTriggered("SUPER + H".to_string()))?;
    assert!(engine.backend().cloaked.contains(&WindowId(201)));
    assert_eq!(engine.minimize_stack(), &[WindowId(202), WindowId(201)]);
    assert_eq!(engine.focused_window(), None);

    // Restore via SUPER + H -> pops 201 (LIFO), uncloaks it, and retiles
    engine.handle_platform_event(PlatformEvent::HotkeyTriggered("SUPER + H".to_string()))?;
    assert!(!engine.backend().cloaked.contains(&WindowId(201)));
    assert_eq!(engine.minimize_stack(), &[WindowId(202)]);
    assert_eq!(engine.focused_window(), Some(WindowId(201)));

    // Live config reload with updated gaps_out must preserve both managed windows (201 & 202)
    // and their workspace assignments while retiling visible window 201 with new gaps
    hypr.general.gaps_out = 20;
    engine.reload_config(hypr, shell)?;
    assert_eq!(engine.window_count(), 2);
    assert_eq!(
        engine.window(WindowId(201)).map(|w| &w.assigned_workspace),
        Some(&WorkspaceId::Numbered(1))
    );
    assert_eq!(
        engine.window(WindowId(202)).map(|w| &w.assigned_workspace),
        Some(&WorkspaceId::Numbered(1))
    );
    // Single tiled window 201 on 1920x1200 with gaps_out=20 => (20, 20, 1880, 1160),
    // expanded by (0, 7, 7, 7) => (13, 20, 1894, 1167)
    assert_eq!(
        engine.backend().rects.get(&WindowId(201)),
        Some(&PhysicalRect::new(13, 20, 1894, 1167))
    );
    assert!(
        engine
            .drain_events()
            .into_iter()
            .any(|ev| matches!(ev, IpcEvent::ConfigReloaded))
    );

    // Window 202 is still cloaked on the minimize stack; ShutdownRequested must uncloak all
    assert!(engine.backend().cloaked.contains(&WindowId(202)));
    engine.handle_platform_event(PlatformEvent::ShutdownRequested)?;
    assert_eq!(engine.backend().cloaked, std::collections::HashSet::new());
    assert!(engine.backend().ledger.is_empty());
    Ok(())
}

#[test]
fn special_workspace_toggle_fullscreen_floating_cycle_and_idle_flow() -> Result<(), CompositorError>
{
    let (hypr, shell) = load_base_configs()?;
    let mut engine = CompositorEngine::new(hypr, shell, MockBackend::with_default_monitors())?;

    engine.handle_platform_event(PlatformEvent::WindowCreated(make_window(
        301, 4001, "Alpha", "Term", "term.exe",
    )))?;
    engine.handle_platform_event(PlatformEvent::WindowCreated(make_window(
        302, 4002, "Beta", "Term", "term.exe",
    )))?;

    // CycleNextWindow switches focus between 302 and 301
    assert_eq!(engine.focused_window(), Some(WindowId(302)));
    engine.handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::CycleNextWindow))?;
    assert_eq!(engine.focused_window(), Some(WindowId(301)));

    // ToggleFullscreen expands 301 to full monitor bounds (expanded by frame insets)
    engine.handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::ToggleFullscreen))?;
    assert!(
        engine
            .window(WindowId(301))
            .is_some_and(|w| w.is_fullscreen)
    );
    assert_eq!(
        engine.backend().rects.get(&WindowId(301)),
        Some(&PhysicalRect::new(-7, 0, 1934, 1207))
    );
    engine.handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::ToggleFullscreen))?;
    assert!(
        !engine
            .window(WindowId(301))
            .is_some_and(|w| w.is_fullscreen)
    );

    // ToggleFloating switches 301 to floating and back
    engine.handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::ToggleFloating))?;
    assert!(engine.window(WindowId(301)).is_some_and(|w| w.is_floating));
    engine.handle_ipc_request(IpcRequest::Dispatch(DispatchCommand::ToggleFloating))?;
    assert!(!engine.window(WindowId(301)).is_some_and(|w| w.is_floating));

    // ToggleSpecialWorkspace toggles overlay on active monitor
    engine.handle_ipc_request(IpcRequest::Dispatch(
        DispatchCommand::ToggleSpecialWorkspace("special".to_string()),
    ))?;
    assert_eq!(
        engine.workspaces().active_special(MonitorId(1)),
        Some("special")
    );
    engine.handle_ipc_request(IpcRequest::Dispatch(
        DispatchCommand::ToggleSpecialWorkspace("special".to_string()),
    ))?;
    assert_eq!(engine.workspaces().active_special(MonitorId(1)), None);

    // IdleMachine integration: charging suppresses Lock(180) and fires DpmsOff(300)
    engine.handle_platform_event(PlatformEvent::PowerStateChanged { is_charging: true })?;
    let mut actions = Vec::new();
    engine.step_idle(320, false, false, &mut actions);
    assert_eq!(actions, vec![IdleAction::DpmsOff]);
    assert_eq!(engine.on_user_activity(), Some(IdleAction::DpmsOn));
    Ok(())
}

#[cfg(unix)]
mod unix_ipc_tests {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{SystemTime, UNIX_EPOCH};

    use hyprwin::ipc_transport::{
        IpcSocketListener, TransportError, read_frame, send_request_over_socket, serve_one_or_until,
    };
    use hyprwin_core::{DrawerTarget, MAX_IPC_FRAME_BYTES};

    use super::*;

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn unix_socket_ipc_roundtrip_and_oversized_frame_rejection()
    -> Result<(), Box<dyn std::error::Error>> {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seq = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let sock_dir = std::env::temp_dir().join(format!(
            "hyprwin_ipc_int_{}_{unique}_{seq}",
            std::process::id()
        ));
        std::fs::create_dir_all(&sock_dir)?;
        let sock_path = sock_dir.join("daemon.sock");

        let (hypr, shell) = load_base_configs()?;
        let engine = Arc::new(Mutex::new(CompositorEngine::new(
            hypr,
            shell,
            MockBackend::with_default_monitors(),
        )?));
        let engine_srv = Arc::clone(&engine);

        let listener = IpcSocketListener::bind(&sock_path)?;
        let stop = AtomicBool::new(false);
        let server_handle = std::thread::spawn(move || -> Result<usize, TransportError> {
            serve_one_or_until(&listener, Some(6), &stop, |req| {
                let Ok(mut guard) = engine_srv.lock() else {
                    return IpcResponse::Error("compositor mutex poisoned".to_string());
                };
                match guard.handle_ipc_request(req) {
                    Ok(resp) => resp,
                    Err(err) => IpcResponse::Error(err.to_string()),
                }
            })
        });

        // 1. Ping
        let ping_resp = send_request_over_socket(&sock_path, &IpcRequest::Ping)?;
        assert_eq!(ping_resp, IpcResponse::Ack("pong".to_string()));

        // 2. QueryMonitors
        let mon_resp = send_request_over_socket(&sock_path, &IpcRequest::QueryMonitors)?;
        match mon_resp {
            IpcResponse::Monitors(monitors) => {
                assert_eq!(monitors.len(), 2);
                assert_eq!(monitors[0].id, MonitorId(1));
                assert_eq!(monitors[0].active_workspace, 1);
            }
            other => return Err(format!("unexpected QueryMonitors response: {other:?}").into()),
        }

        // 3. FocusWorkspace(3)
        let ws_resp = send_request_over_socket(
            &sock_path,
            &IpcRequest::Dispatch(DispatchCommand::FocusWorkspace(3)),
        )?;
        assert_eq!(ws_resp, IpcResponse::Ack("focused workspace 3".to_string()));

        // 4. ToggleDrawer(Bar)
        let drawer_resp =
            send_request_over_socket(&sock_path, &IpcRequest::ToggleDrawer(DrawerTarget::Bar))?;
        assert_eq!(
            drawer_resp,
            IpcResponse::Ack("drawer Bar open=true".to_string())
        );

        // 5. Oversized > MAX_IPC_FRAME_BYTES frame rejection over live Unix socket
        {
            let mut raw_stream = UnixStream::connect(&sock_path)?;
            let oversized_len = u32::try_from(MAX_IPC_FRAME_BYTES + 1)?;
            raw_stream.write_all(&oversized_len.to_le_bytes())?;
            raw_stream.flush()?;
            let err_resp: IpcResponse = read_frame(&mut raw_stream)?;
            match err_resp {
                IpcResponse::Error(msg) => {
                    assert!(
                        msg.contains("exceeds maximum"),
                        "expected FrameTooLarge message, got: {msg}"
                    );
                }
                other => {
                    return Err(format!(
                        "expected Error response for oversized frame, got {other:?}"
                    )
                    .into());
                }
            }
        }

        // 6. Server remains healthy after oversized frame rejection
        let final_ping = send_request_over_socket(&sock_path, &IpcRequest::Ping)?;
        assert_eq!(final_ping, IpcResponse::Ack("pong".to_string()));

        let served = server_handle
            .join()
            .map_err(|_| "server thread panicked")??;
        assert_eq!(served, 6);

        {
            let mut guard = engine.lock().map_err(|_| "compositor mutex poisoned")?;
            assert_eq!(guard.workspaces().active_workspace(MonitorId(1)), 3);
            assert!(guard.shell_state().is_drawer_open(DrawerTarget::Bar));
            let events = guard.drain_events();
            assert!(events.contains(&IpcEvent::WorkspaceChanged {
                monitor: MonitorId(1),
                workspace: 3,
            }));
            assert!(events.contains(&IpcEvent::DrawerToggled {
                drawer: DrawerTarget::Bar,
                open: true,
            }));
        }

        let _ = std::fs::remove_dir_all(&sock_dir);
        Ok(())
    }
}
