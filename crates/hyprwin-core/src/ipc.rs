//! Typed IPC request/response/event protocol and CLI command parser.

use std::fmt;

use crate::dwindle::WindowId;
use crate::geometry::MonitorId;

/// Hard frame size limit (64 KiB) enforced on Named Pipe IPC reads.
pub const MAX_IPC_FRAME_BYTES: usize = 65_536;

/// Named UI drawers exposed by the Caelestia-compatible shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DrawerTarget {
    Bar,
    Sidebar,
    Session,
    Launcher,
    Dashboard,
    Nexus,
    Picker,
    Cheatsheet,
}

impl DrawerTarget {
    /// Parses a drawer name (case-insensitive).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bar" => Some(Self::Bar),
            "sidebar" => Some(Self::Sidebar),
            "session" => Some(Self::Session),
            "launcher" => Some(Self::Launcher),
            "dashboard" => Some(Self::Dashboard),
            "nexus" => Some(Self::Nexus),
            "picker" => Some(Self::Picker),
            "cheatsheet" => Some(Self::Cheatsheet),
            _ => None,
        }
    }
}

/// Shell installation / recovery lifecycle subcommands (`hyprwin shell ...`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellLifecycleCommand {
    Install,
    Uninstall,
    Status,
}

/// Compositor dispatcher command equivalent to `hyprctl dispatch ...`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchCommand {
    CycleNextWindow,
    ToggleFloating,
    ToggleFullscreen,
    ToggleSplit,
    FocusWorkspace(u8),
    ToggleSpecialWorkspace(String),
    MinimizeToggle,
    ReloadConfig,
}

/// Requests sent from `hyprwin` CLI or compiled keybinds to the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcRequest {
    Ping,
    QueryMonitors,
    QueryWorkspaces,
    ToggleDrawer(DrawerTarget),
    OpenNexus,
    OpenClipPicker,
    AdjustBrightness { delta_percent: i8 },
    Dispatch(DispatchCommand),
    ShellLifecycle(ShellLifecycleCommand),
}

/// Summary of an active monitor returned in [`IpcResponse::Monitors`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorSummary {
    pub id: MonitorId,
    pub name: String,
    pub active_workspace: u8,
}

/// Summary of a workspace returned in [`IpcResponse::Workspaces`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSummary {
    pub workspace_id: String,
    pub window_count: usize,
}

/// Structured responses returned by the `HyprWin` daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcResponse {
    Ack(String),
    Monitors(Vec<MonitorSummary>),
    Workspaces(Vec<WorkspaceSummary>),
    Error(String),
}

/// Asynchronous state-delta events pushed over the `-events` Named Pipe to `hyprwin-shell`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcEvent {
    WorkspaceChanged {
        monitor: MonitorId,
        workspace: u8,
    },
    ActiveWindowChanged {
        window: Option<WindowId>,
        title: String,
    },
    MonitorChanged,
    DrawerToggled {
        drawer: DrawerTarget,
        open: bool,
    },
    ConfigReloaded,
    ErrorToast {
        title: String,
        detail: String,
    },
}

/// Error returned when parsing CLI arguments into an [`IpcRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseCommandError {
    EmptyCommand,
    UnknownCommand(String),
    InvalidArguments(String),
}

impl fmt::Display for ParseCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCommand => f.write_str("no IPC command provided"),
            Self::UnknownCommand(cmd) => write!(f, "unknown IPC command `{cmd}`"),
            Self::InvalidArguments(msg) => write!(f, "invalid command arguments: {msg}"),
        }
    }
}

impl std::error::Error for ParseCommandError {}

/// Parses `hyprctl`, `qs ipc call`, and `hyprwin shell` CLI arguments into an [`IpcRequest`].
///
/// # Errors
/// Returns [`ParseCommandError`] if the command or its arguments are unrecognized.
pub fn parse_cli_args<S: AsRef<str>>(args: &[S]) -> Result<IpcRequest, ParseCommandError> {
    let tokens: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
    match tokens.as_slice() {
        [] => Err(ParseCommandError::EmptyCommand),
        ["ping" | "TEST_ALIVE"] => Ok(IpcRequest::Ping),
        ["monitors"] => Ok(IpcRequest::QueryMonitors),
        ["workspaces"] => Ok(IpcRequest::QueryWorkspaces),
        ["reload"] => Ok(IpcRequest::Dispatch(DispatchCommand::ReloadConfig)),
        ["drawers", "toggle", target] => DrawerTarget::parse(target)
            .map(IpcRequest::ToggleDrawer)
            .ok_or_else(|| {
                ParseCommandError::InvalidArguments(format!("unknown drawer `{target}`"))
            }),
        ["nexus", "open"] => Ok(IpcRequest::OpenNexus),
        ["picker", "openClip"] => Ok(IpcRequest::OpenClipPicker),
        ["brightness", "increment"] => Ok(IpcRequest::AdjustBrightness { delta_percent: 5 }),
        ["brightness", "decrement"] => Ok(IpcRequest::AdjustBrightness { delta_percent: -5 }),
        ["shell", "install"] => Ok(IpcRequest::ShellLifecycle(ShellLifecycleCommand::Install)),
        ["shell", "uninstall"] => Ok(IpcRequest::ShellLifecycle(ShellLifecycleCommand::Uninstall)),
        ["shell", "status"] => Ok(IpcRequest::ShellLifecycle(ShellLifecycleCommand::Status)),
        ["dispatch", rest @ ..] => parse_dispatch(rest),
        [head, ..] => Err(ParseCommandError::UnknownCommand((*head).to_string())),
    }
}

fn parse_dispatch(tokens: &[&str]) -> Result<IpcRequest, ParseCommandError> {
    match tokens {
        ["cyclenext"] => Ok(IpcRequest::Dispatch(DispatchCommand::CycleNextWindow)),
        ["togglefloating"] => Ok(IpcRequest::Dispatch(DispatchCommand::ToggleFloating)),
        ["fullscreen"] => Ok(IpcRequest::Dispatch(DispatchCommand::ToggleFullscreen)),
        ["togglesplit"] => Ok(IpcRequest::Dispatch(DispatchCommand::ToggleSplit)),
        ["minimizetoggle"] => Ok(IpcRequest::Dispatch(DispatchCommand::MinimizeToggle)),
        ["workspace", num] => {
            let ws = num.parse::<u8>().map_err(|_| {
                ParseCommandError::InvalidArguments(format!("invalid workspace number `{num}`"))
            })?;
            Ok(IpcRequest::Dispatch(DispatchCommand::FocusWorkspace(ws)))
        }
        ["togglespecialworkspace", name] => Ok(IpcRequest::Dispatch(
            DispatchCommand::ToggleSpecialWorkspace((*name).to_string()),
        )),
        _ => Err(ParseCommandError::InvalidArguments(
            "unrecognized dispatch arguments".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_caelestia_hyprctl_and_shell_lifecycle_commands() -> Result<(), ParseCommandError> {
        assert_eq!(
            parse_cli_args(&["drawers", "toggle", "bar"])?,
            IpcRequest::ToggleDrawer(DrawerTarget::Bar)
        );
        assert_eq!(
            parse_cli_args(&["picker", "openClip"])?,
            IpcRequest::OpenClipPicker
        );
        assert_eq!(
            parse_cli_args(&["dispatch", "workspace", "3"])?,
            IpcRequest::Dispatch(DispatchCommand::FocusWorkspace(3))
        );
        assert_eq!(
            parse_cli_args(&["shell", "install"])?,
            IpcRequest::ShellLifecycle(ShellLifecycleCommand::Install)
        );
        Ok(())
    }

    #[test]
    fn rejects_unknown_drawer() {
        let res = parse_cli_args(&["drawers", "toggle", "nonexistent"]);
        assert!(matches!(res, Err(ParseCommandError::InvalidArguments(_))));
    }
}
