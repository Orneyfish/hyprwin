//! Typed IPC request/response/event protocol and CLI command parser.

use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::dwindle::WindowId;
use crate::geometry::MonitorId;

/// Hard frame size limit (64 KiB) enforced on Named Pipe IPC reads.
pub const MAX_IPC_FRAME_BYTES: usize = 65_536;

/// Named UI drawers exposed by the Caelestia-compatible shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShellLifecycleCommand {
    Install,
    Uninstall,
    Status,
}

/// Compositor dispatcher command equivalent to `hyprctl dispatch ...`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorSummary {
    pub id: MonitorId,
    pub name: String,
    pub active_workspace: u8,
}

/// Summary of a workspace returned in [`IpcResponse::Workspaces`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSummary {
    pub workspace_id: String,
    pub window_count: usize,
}

/// Structured responses returned by the `HyprWin` daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpcResponse {
    Ack(String),
    Monitors(Vec<MonitorSummary>),
    Workspaces(Vec<WorkspaceSummary>),
    Error(String),
}

/// Asynchronous state-delta events pushed over the `-events` Named Pipe to `hyprwin-shell`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// Error returned while encoding or decoding length-prefixed JSON IPC frames.
#[derive(Debug)]
pub enum IpcCodecError {
    FrameTooLarge { len: usize, max: usize },
    IncompleteHeader { available: usize },
    IncompletePayload { expected: usize, available: usize },
    Json(serde_json::Error),
}

impl fmt::Display for IpcCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameTooLarge { len, max } => {
                write!(
                    f,
                    "IPC frame payload size {len} exceeds maximum {max} bytes"
                )
            }
            Self::IncompleteHeader { available } => {
                write!(
                    f,
                    "incomplete IPC frame header: expected 4 bytes, got {available}"
                )
            }
            Self::IncompletePayload {
                expected,
                available,
            } => write!(
                f,
                "incomplete IPC frame payload: expected {expected} bytes, got {available}"
            ),
            Self::Json(err) => write!(f, "IPC JSON codec error: {err}"),
        }
    }
}

impl std::error::Error for IpcCodecError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(err) => Some(err),
            Self::FrameTooLarge { .. }
            | Self::IncompleteHeader { .. }
            | Self::IncompletePayload { .. } => None,
        }
    }
}

impl From<serde_json::Error> for IpcCodecError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

/// Encodes `msg` as a 4-byte little-endian `u32` length prefix followed by UTF-8 JSON bytes.
///
/// # Errors
/// Returns [`IpcCodecError::Json`] if serialization fails, or [`IpcCodecError::FrameTooLarge`]
/// if the serialized payload exceeds [`MAX_IPC_FRAME_BYTES`].
pub fn encode_frame<T: Serialize>(msg: &T) -> Result<Vec<u8>, IpcCodecError> {
    let payload = serde_json::to_vec(msg)?;
    if payload.len() > MAX_IPC_FRAME_BYTES {
        return Err(IpcCodecError::FrameTooLarge {
            len: payload.len(),
            max: MAX_IPC_FRAME_BYTES,
        });
    }
    let len_u32 = u32::try_from(payload.len()).map_err(|_| IpcCodecError::FrameTooLarge {
        len: payload.len(),
        max: MAX_IPC_FRAME_BYTES,
    })?;
    let mut framed = Vec::with_capacity(4 + payload.len());
    framed.extend_from_slice(&len_u32.to_le_bytes());
    framed.extend_from_slice(&payload);
    Ok(framed)
}

/// Decodes a single JSON IPC frame payload (without the 4-byte length prefix).
///
/// # Errors
/// Returns [`IpcCodecError::FrameTooLarge`] if `frame_payload` exceeds [`MAX_IPC_FRAME_BYTES`],
/// or [`IpcCodecError::Json`] if deserialization fails.
pub fn decode_frame<T: DeserializeOwned>(frame_payload: &[u8]) -> Result<T, IpcCodecError> {
    if frame_payload.len() > MAX_IPC_FRAME_BYTES {
        return Err(IpcCodecError::FrameTooLarge {
            len: frame_payload.len(),
            max: MAX_IPC_FRAME_BYTES,
        });
    }
    Ok(serde_json::from_slice(frame_payload)?)
}

/// Decodes one length-prefixed JSON IPC frame from `bytes`, returning `(message, total_bytes_consumed)`.
///
/// Enforces [`MAX_IPC_FRAME_BYTES`] before reading the payload slice.
///
/// # Errors
/// Returns [`IpcCodecError`] if the header or payload is incomplete, the declared length exceeds
/// [`MAX_IPC_FRAME_BYTES`], or JSON deserialization fails.
pub fn decode_length_prefixed<T: DeserializeOwned>(
    bytes: &[u8],
) -> Result<(T, usize), IpcCodecError> {
    let Some((header, rest)) = bytes.split_at_checked(4) else {
        return Err(IpcCodecError::IncompleteHeader {
            available: bytes.len(),
        });
    };
    let header_bytes: [u8; 4] = header
        .try_into()
        .map_err(|_| IpcCodecError::IncompleteHeader {
            available: bytes.len(),
        })?;
    let raw_len = u32::from_le_bytes(header_bytes);
    let payload_len = usize::try_from(raw_len).map_err(|_| IpcCodecError::FrameTooLarge {
        len: usize::MAX,
        max: MAX_IPC_FRAME_BYTES,
    })?;
    if payload_len > MAX_IPC_FRAME_BYTES {
        return Err(IpcCodecError::FrameTooLarge {
            len: payload_len,
            max: MAX_IPC_FRAME_BYTES,
        });
    }
    let Some((payload, _trailing)) = rest.split_at_checked(payload_len) else {
        return Err(IpcCodecError::IncompletePayload {
            expected: payload_len,
            available: rest.len(),
        });
    };
    let msg = decode_frame(payload)?;
    Ok((msg, 4 + payload_len))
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

    #[test]
    fn roundtrips_ipc_request_response_and_event_frames() -> Result<(), IpcCodecError> {
        let req = IpcRequest::Dispatch(DispatchCommand::ToggleSpecialWorkspace(
            "special".to_string(),
        ));
        let req_bytes = encode_frame(&req)?;
        let (decoded_req, consumed_req) = decode_length_prefixed::<IpcRequest>(&req_bytes)?;
        assert_eq!(decoded_req, req);
        assert_eq!(consumed_req, req_bytes.len());

        let resp = IpcResponse::Monitors(vec![MonitorSummary {
            id: MonitorId(42),
            name: "BOE 0x0A69".to_string(),
            active_workspace: 2,
        }]);
        let resp_bytes = encode_frame(&resp)?;
        let decoded_resp_direct = decode_frame::<IpcResponse>(&resp_bytes[4..])?;
        assert_eq!(decoded_resp_direct, resp);

        let evt = IpcEvent::ActiveWindowChanged {
            window: Some(WindowId(0xDEAD_BEEF)),
            title: "WezTerm".to_string(),
        };
        let evt_bytes = encode_frame(&evt)?;

        let mut combined = Vec::new();
        combined.extend_from_slice(&resp_bytes);
        combined.extend_from_slice(&evt_bytes);
        let (first, used1) = decode_length_prefixed::<IpcResponse>(&combined)?;
        assert_eq!(first, resp);
        let (second, used2) = decode_length_prefixed::<IpcEvent>(&combined[used1..])?;
        assert_eq!(second, evt);
        assert_eq!(used1 + used2, combined.len());
        Ok(())
    }

    #[test]
    fn rejects_oversized_and_incomplete_ipc_frames() {
        let oversized = IpcResponse::Ack("x".repeat(MAX_IPC_FRAME_BYTES + 1));
        assert!(matches!(
            encode_frame(&oversized),
            Err(IpcCodecError::FrameTooLarge { .. })
        ));

        let big_payload = vec![b' '; MAX_IPC_FRAME_BYTES + 1];
        assert!(matches!(
            decode_frame::<IpcRequest>(&big_payload),
            Err(IpcCodecError::FrameTooLarge { .. })
        ));

        let mut oversized_header = Vec::from(65_537_u32.to_le_bytes());
        oversized_header.extend_from_slice(b"{}");
        assert!(matches!(
            decode_length_prefixed::<IpcRequest>(&oversized_header),
            Err(IpcCodecError::FrameTooLarge { .. })
        ));

        assert!(matches!(
            decode_length_prefixed::<IpcRequest>(&[1, 0, 0]),
            Err(IpcCodecError::IncompleteHeader { available: 3 })
        ));

        let truncated = [10, 0, 0, 0, b'{', b'}'];
        assert!(matches!(
            decode_length_prefixed::<IpcRequest>(&truncated),
            Err(IpcCodecError::IncompletePayload {
                expected: 10,
                available: 2
            })
        ));
    }
}
