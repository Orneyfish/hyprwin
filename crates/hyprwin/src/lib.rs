//! `HyprWin` compositor runtime, IPC transport, and multi-mode entrypoints.

pub mod compositor;
pub mod ipc_transport;

pub use compositor::{CompositorEngine, CompositorError, ManagedWindow};
