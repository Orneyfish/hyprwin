//! Core platform-independent primitives, IPC protocol, and shell state for `HyprWin`.

pub mod color;
pub mod curve;
pub mod dwindle;
pub mod geometry;
pub mod ipc;
pub mod shell;
pub mod workspace;

pub use color::{ColorParseError, Rgba};
pub use curve::CubicBezier;
pub use dwindle::{DwindleTree, NodeId, SplitAxis, WindowId};
pub use geometry::{
    ConnectedMonitor, Insets, LogicalRect, MonitorId, MonitorLayout, MonitorModeRule,
    MonitorPositionRule, MonitorRule, PhysicalRect, resolve_monitors,
};
pub use ipc::{
    DispatchCommand, DrawerTarget, IpcEvent, IpcRequest, IpcResponse, MAX_IPC_FRAME_BYTES,
    MonitorSummary, ParseCommandError, ShellLifecycleCommand, WorkspaceSummary, parse_cli_args,
};
pub use shell::{
    BarConfig, IdleAction, IdleInhibitors, IdleMachine, IdleTimeoutRule, LauncherConfig,
    QuickToggleId, ShellConfig, ShellState, StatusIconId, ToggleEntry, TrayConfig,
};
pub use workspace::{WorkspaceId, WorkspaceManager};
