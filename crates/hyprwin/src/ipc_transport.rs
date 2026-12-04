//! Local IPC transport over Unix domain sockets using length-prefixed JSON framing.

use std::env;
use std::fmt;
use std::path::{Path, PathBuf};

use hyprwin_core::{
    IpcCodecError, IpcEvent, IpcRequest, IpcResponse, decode_length_prefixed, encode_frame,
};

/// IPC message types transmissible as length-prefixed JSON frames.
pub trait IpcMessage: Sized {
    /// Encodes `self` as a 4-byte little-endian length-prefixed JSON frame.
    ///
    /// # Errors
    /// Returns [`IpcCodecError`] if serialization fails or exceeds
    /// [`hyprwin_core::MAX_IPC_FRAME_BYTES`].
    fn encode_ipc_frame(&self) -> Result<Vec<u8>, IpcCodecError>;

    /// Decodes a 4-byte little-endian length-prefixed JSON frame into `(Self, bytes_consumed)`.
    ///
    /// # Errors
    /// Returns [`IpcCodecError`] if the header/payload is incomplete, oversized, or invalid JSON.
    fn decode_ipc_frame(bytes: &[u8]) -> Result<(Self, usize), IpcCodecError>;
}

impl IpcMessage for IpcRequest {
    fn encode_ipc_frame(&self) -> Result<Vec<u8>, IpcCodecError> {
        encode_frame(self)
    }

    fn decode_ipc_frame(bytes: &[u8]) -> Result<(Self, usize), IpcCodecError> {
        decode_length_prefixed(bytes)
    }
}

impl IpcMessage for IpcResponse {
    fn encode_ipc_frame(&self) -> Result<Vec<u8>, IpcCodecError> {
        encode_frame(self)
    }

    fn decode_ipc_frame(bytes: &[u8]) -> Result<(Self, usize), IpcCodecError> {
        decode_length_prefixed(bytes)
    }
}

impl IpcMessage for IpcEvent {
    fn encode_ipc_frame(&self) -> Result<Vec<u8>, IpcCodecError> {
        encode_frame(self)
    }

    fn decode_ipc_frame(bytes: &[u8]) -> Result<(Self, usize), IpcCodecError> {
        decode_length_prefixed(bytes)
    }
}

/// Error returned by IPC socket transport operations.
#[derive(Debug)]
pub enum TransportError {
    /// Underlying OS I/O error.
    Io(std::io::Error),
    /// Frame encoding/decoding or size-limit error.
    Codec(IpcCodecError),
    /// Transport unsupported on the current target OS.
    Unsupported(&'static str),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "IPC socket I/O error: {err}"),
            Self::Codec(err) => write!(f, "IPC codec error: {err}"),
            Self::Unsupported(msg) => write!(f, "IPC transport unsupported: {msg}"),
        }
    }
}

impl std::error::Error for TransportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Codec(err) => Some(err),
            Self::Unsupported(_) => None,
        }
    }
}

impl From<std::io::Error> for TransportError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<IpcCodecError> for TransportError {
    fn from(value: IpcCodecError) -> Self {
        Self::Codec(value)
    }
}

/// Resolves the default IPC socket path, respecting `HYPRWIN_IPC_NAME` and falling
/// back to a user-scoped socket inside `$XDG_RUNTIME_DIR` or `/tmp`.
pub fn default_ipc_socket_path() -> PathBuf {
    let env_name = env::var("HYPRWIN_IPC_NAME").ok();
    resolve_ipc_socket_path(env_name.as_deref())
}

/// Resolves an IPC socket path given an optional override string (either a bare
/// channel name like `"hyprwin-test-1"` or an explicit file path).
pub fn resolve_ipc_socket_path(name_override: Option<&str>) -> PathBuf {
    let base_dir = env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map_or_else(env::temp_dir, PathBuf::from);

    if let Some(raw) = name_override.map(str::trim).filter(|s| !s.is_empty()) {
        let candidate = Path::new(raw);
        if candidate.is_absolute() || raw.contains('/') || raw.contains('\\') {
            return candidate.to_path_buf();
        }
        let file_name = if candidate
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("sock"))
        {
            raw.to_string()
        } else {
            format!("{raw}.sock")
        };
        return base_dir.join(file_name);
    }

    let user = env::var("USER")
        .or_else(|_| env::var("LOGNAME"))
        .unwrap_or_else(|_| "default".to_string());
    let sanitized: String = user
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    base_dir.join(format!("hyprwin-{sanitized}.sock"))
}

#[cfg(unix)]
mod unix_impl {
    use std::io::{ErrorKind, Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use hyprwin_core::{IpcCodecError, IpcRequest, IpcResponse, MAX_IPC_FRAME_BYTES};

    use super::{IpcMessage, TransportError};

    const SOCKET_IO_TIMEOUT: Duration = Duration::from_secs(5);
    const ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(5);

    /// RAII Unix domain socket listener that unlinks its socket path on [`Drop`].
    #[derive(Debug)]
    pub struct IpcSocketListener {
        inner: UnixListener,
        path: PathBuf,
    }

    impl IpcSocketListener {
        /// Binds a Unix domain socket at `path`, removing any stale disconnected socket file first.
        ///
        /// # Errors
        /// Returns [`TransportError::Io`] if parent directory creation, stale socket inspection,
        /// or binding fails.
        pub fn bind(path: &Path) -> Result<Self, TransportError> {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            if path.exists() {
                match UnixStream::connect(path) {
                    Ok(_) => {
                        return Err(TransportError::Io(std::io::Error::new(
                            ErrorKind::AddrInUse,
                            format!("IPC socket {} is already active", path.display()),
                        )));
                    }
                    Err(err)
                        if matches!(
                            err.kind(),
                            ErrorKind::ConnectionRefused | ErrorKind::NotFound
                        ) =>
                    {
                        let _ = std::fs::remove_file(path);
                    }
                    Err(err) => return Err(TransportError::Io(err)),
                }
            }
            let inner = UnixListener::bind(path)?;
            Ok(Self {
                inner,
                path: path.to_path_buf(),
            })
        }

        /// Returns the bound filesystem path of this listener.
        pub fn path(&self) -> &Path {
            &self.path
        }

        /// Returns a reference to the underlying [`UnixListener`].
        pub const fn listener(&self) -> &UnixListener {
            &self.inner
        }
    }

    impl Drop for IpcSocketListener {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    /// Writes a length-prefixed JSON frame to `writer`, enforcing [`MAX_IPC_FRAME_BYTES`].
    ///
    /// # Errors
    /// Returns [`TransportError`] on serialization failure, frame overflow, or I/O error.
    pub fn write_frame<W: Write, T: IpcMessage>(
        writer: &mut W,
        msg: &T,
    ) -> Result<(), TransportError> {
        let framed = msg.encode_ipc_frame()?;
        writer.write_all(&framed)?;
        writer.flush()?;
        Ok(())
    }

    /// Reads one length-prefixed JSON frame from `reader`, rejecting payloads larger than
    /// [`MAX_IPC_FRAME_BYTES`] before allocating the payload buffer.
    ///
    /// # Errors
    /// Returns [`TransportError`] on I/O failure, oversized header, or invalid JSON.
    pub fn read_frame<R: Read, T: IpcMessage>(reader: &mut R) -> Result<T, TransportError> {
        let mut header = [0_u8; 4];
        reader.read_exact(&mut header)?;
        let raw_len = u32::from_le_bytes(header);
        let payload_len = usize::try_from(raw_len).map_err(|_| IpcCodecError::FrameTooLarge {
            len: usize::MAX,
            max: MAX_IPC_FRAME_BYTES,
        })?;
        if payload_len > MAX_IPC_FRAME_BYTES {
            return Err(TransportError::Codec(IpcCodecError::FrameTooLarge {
                len: payload_len,
                max: MAX_IPC_FRAME_BYTES,
            }));
        }

        let mut buf = vec![0_u8; 4 + payload_len];
        buf[..4].copy_from_slice(&header);
        reader.read_exact(&mut buf[4..])?;
        let (msg, _consumed) = T::decode_ipc_frame(&buf)?;
        Ok(msg)
    }

    /// Connects to the Unix domain socket at `path`, sends `request`, and returns the decoded
    /// [`IpcResponse`].
    ///
    /// # Errors
    /// Returns [`TransportError`] if connecting, writing, or decoding the response fails.
    pub fn send_request_over_socket(
        path: &Path,
        request: &IpcRequest,
    ) -> Result<IpcResponse, TransportError> {
        let mut stream = UnixStream::connect(path)?;
        stream.set_read_timeout(Some(SOCKET_IO_TIMEOUT))?;
        stream.set_write_timeout(Some(SOCKET_IO_TIMEOUT))?;
        write_frame(&mut stream, request)?;
        read_frame(&mut stream)
    }

    /// Serves requests from `listener` until either `max_requests` connections are processed
    /// or `stop` becomes `true`, returning the total number of handled connections.
    ///
    /// Frames exceeding [`MAX_IPC_FRAME_BYTES`] or failing JSON decoding receive an
    /// [`IpcResponse::Error`] reply without crashing or blocking the server.
    ///
    /// # Errors
    /// Returns [`TransportError::Io`] if configuring or accepting on the listener fails.
    pub fn serve_one_or_until<F>(
        listener: &IpcSocketListener,
        max_requests: Option<usize>,
        stop: &AtomicBool,
        mut handler: F,
    ) -> Result<usize, TransportError>
    where
        F: FnMut(IpcRequest) -> IpcResponse,
    {
        if max_requests == Some(0) {
            return Ok(0);
        }
        listener.inner.set_nonblocking(true)?;
        let mut served = 0_usize;

        while !stop.load(Ordering::Acquire) && max_requests.is_none_or(|max| served < max) {
            match listener.inner.accept() {
                Ok((mut stream, _addr)) => {
                    stream.set_nonblocking(false)?;
                    stream.set_read_timeout(Some(SOCKET_IO_TIMEOUT))?;
                    stream.set_write_timeout(Some(SOCKET_IO_TIMEOUT))?;

                    match read_frame::<_, IpcRequest>(&mut stream) {
                        Ok(req) => {
                            let resp = handler(req);
                            let _ = write_frame(&mut stream, &resp);
                            served += 1;
                        }
                        Err(TransportError::Codec(codec_err)) => {
                            let err_resp = IpcResponse::Error(codec_err.to_string());
                            let _ = write_frame(&mut stream, &err_resp);
                            served += 1;
                        }
                        Err(TransportError::Io(io_err))
                            if io_err.kind() == ErrorKind::UnexpectedEof =>
                        {
                            served += 1;
                        }
                        Err(err) => {
                            let err_resp = IpcResponse::Error(err.to_string());
                            let _ = write_frame(&mut stream, &err_resp);
                            served += 1;
                        }
                    }
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(ACCEPT_POLL_INTERVAL);
                }
                Err(err) => return Err(TransportError::Io(err)),
            }
        }

        Ok(served)
    }
}

#[cfg(not(unix))]
mod non_unix_impl {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    use hyprwin_core::{IpcRequest, IpcResponse};

    use super::TransportError;

    /// Stub Unix socket listener for non-Unix targets (Windows uses Named Pipes in M2).
    #[derive(Debug)]
    pub struct IpcSocketListener {
        path: PathBuf,
    }

    impl IpcSocketListener {
        /// Returns [`TransportError::Unsupported`] on non-Unix platforms.
        ///
        /// # Errors
        /// Always returns [`TransportError::Unsupported`] on non-Unix platforms.
        pub fn bind(path: &Path) -> Result<Self, TransportError> {
            let _ = path;
            Err(TransportError::Unsupported(
                "Unix domain socket IPC is only available on Unix targets",
            ))
        }

        /// Returns the configured path.
        pub fn path(&self) -> &Path {
            &self.path
        }
    }

    /// Sends an [`IpcRequest`] over a local socket (unsupported on non-Unix targets).
    ///
    /// # Errors
    /// Always returns [`TransportError::Unsupported`] on non-Unix platforms.
    pub fn send_request_over_socket(
        path: &Path,
        request: &IpcRequest,
    ) -> Result<IpcResponse, TransportError> {
        let _ = (path, request);
        Err(TransportError::Unsupported(
            "Unix domain socket IPC is only available on Unix targets",
        ))
    }

    /// Serves local socket requests (unsupported on non-Unix targets).
    ///
    /// # Errors
    /// Always returns [`TransportError::Unsupported`] on non-Unix platforms.
    pub fn serve_one_or_until<F>(
        listener: &IpcSocketListener,
        max_requests: Option<usize>,
        stop: &AtomicBool,
        handler: F,
    ) -> Result<usize, TransportError>
    where
        F: FnMut(IpcRequest) -> IpcResponse,
    {
        let _ = (listener, max_requests, stop, handler);
        Err(TransportError::Unsupported(
            "Unix domain socket IPC is only available on Unix targets",
        ))
    }
}

#[cfg(not(unix))]
pub use non_unix_impl::{IpcSocketListener, send_request_over_socket, serve_one_or_until};
#[cfg(unix)]
pub use unix_impl::{
    IpcSocketListener, read_frame, send_request_over_socket, serve_one_or_until, write_frame,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_env_override_and_user_scoped_paths() {
        let named = resolve_ipc_socket_path(Some("hyprwin-worker-99"));
        assert!(named.ends_with("hyprwin-worker-99.sock"));

        let explicit = resolve_ipc_socket_path(Some("/tmp/custom-hyprwin.sock"));
        assert_eq!(explicit, PathBuf::from("/tmp/custom-hyprwin.sock"));

        let fallback = resolve_ipc_socket_path(None);
        let file = fallback
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        assert!(
            file.starts_with("hyprwin-")
                && fallback
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("sock"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn read_frame_rejects_oversized_length_before_allocating() {
        use hyprwin_core::MAX_IPC_FRAME_BYTES;
        use std::io::Cursor;

        let oversized_len = u32::try_from(MAX_IPC_FRAME_BYTES + 1).unwrap_or(u32::MAX);
        let bytes = oversized_len.to_le_bytes();
        let mut cursor = Cursor::new(&bytes[..]);
        let res: Result<IpcRequest, TransportError> = read_frame(&mut cursor);
        assert!(matches!(
            res,
            Err(TransportError::Codec(IpcCodecError::FrameTooLarge { .. }))
        ));
    }
}
