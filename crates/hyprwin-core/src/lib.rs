//! Core platform-independent primitives, IPC protocol, and shell state for `HyprWin`.

pub mod color;
pub mod curve;
pub mod dwindle;
pub mod geometry;
pub mod ipc;
pub mod keybind;
pub mod rules;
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
    DispatchCommand, DrawerTarget, IpcCodecError, IpcEvent, IpcRequest, IpcResponse,
    MAX_IPC_FRAME_BYTES, MonitorSummary, ParseCommandError, ShellLifecycleCommand,
    WorkspaceSummary, decode_frame, decode_length_prefixed, encode_frame, parse_cli_args,
};
pub use keybind::{KeyCode, KeybindCombo, KeybindEntry, KeybindParseError, KeybindTable, ModMask};
pub use rules::{
    EvaluatedWindowRule, GeomExprError, GeomVars, WindowQuery, WindowRuleEngine, WindowRuleError,
    WindowRuleInput, eval_geom_expr,
};
pub use shell::{
    BarConfig, IdleAction, IdleInhibitors, IdleMachine, IdleTimeoutRule, LauncherConfig,
    QuickToggleId, ShellConfig, ShellConfigError, ShellState, StatusIconId, ToggleEntry,
    TrayConfig,
};
pub use workspace::{WorkspaceId, WorkspaceManager};
