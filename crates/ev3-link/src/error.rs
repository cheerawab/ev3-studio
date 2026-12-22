//! Error type shared by every module of the crate.

use std::fmt;

use crate::names::NameError;
use crate::protocol::SystemStatus;

/// Everything that can go wrong while talking to a brick (or the mock brick).
#[derive(Debug)]
pub enum LinkError {
    /// Operating-system I/O error (socket, serial device, local file system).
    Io(std::io::Error),
    /// No (matching) reply arrived within the timeout.
    Timeout,
    /// A project / program / path name the brick would reject.
    InvalidName(NameError),
    /// Bytes on the wire that do not follow the EV3 protocol.
    Protocol(String),
    /// The brick answered a system command with an error status.
    System {
        /// System command code (e.g. `0x92` = BEGIN_DOWNLOAD).
        command: u8,
        /// Status byte returned by the brick.
        status: SystemStatus,
    },
    /// The brick answered a direct command with `DIRECT_REPLY_ERROR` (0x04).
    DirectFailed,
    /// `opFILE LOAD_IMAGE` reported image size 0: the file is missing / unreadable, or
    /// another program is already running in the user slot (the firmware does not report
    /// this as an error, see [`crate::direct::run_program_checked`]).
    ProgramNotLoaded {
        /// Path given to LOAD_IMAGE.
        path: String,
    },
    /// USB HID layer error (only produced with the `usb` feature).
    Usb(String),
    /// WiFi discovery / handshake failed.
    Handshake(String),
}

impl LinkError {
    /// Stable code and short English detail for a user interface (`desktop.err.<code>` in the
    /// app's translations); the desktop app and the web version share it.
    pub fn code_detail(&self) -> (&'static str, String) {
        use std::io::ErrorKind;
        let detail = self.to_string();
        match self {
            LinkError::Io(io) => match io.kind() {
                ErrorKind::AddrInUse => ("wifi_port_busy", detail),
                ErrorKind::NotFound => ("not_found", detail),
                ErrorKind::PermissionDenied => ("permission", detail),
                ErrorKind::UnexpectedEof | ErrorKind::BrokenPipe | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => ("link_lost", detail),
                _ => ("io", detail),
            },
            LinkError::Timeout => ("timeout", detail),
            LinkError::InvalidName(n) => match n {
                NameError::Empty => ("name_empty", n.to_string()),
                NameError::TooLong { max, .. } => ("name_too_long", max.to_string()),
                NameError::InvalidChar(c) => ("name_char", c.to_string()),
                NameError::EdgeSpace => ("name_space", n.to_string()),
                NameError::Reserved(r) => ("name_reserved", r.to_string()),
                NameError::PathTooLong { .. } => ("path_too_long", n.to_string()),
            },
            LinkError::Protocol(m) => ("protocol", m.clone()),
            LinkError::System { status: SystemStatus::SizeError, .. } => ("brick_full", detail),
            LinkError::System { .. } => ("brick_rejected", detail),
            LinkError::DirectFailed => ("direct_failed", detail),
            LinkError::ProgramNotLoaded { path } => ("program_not_loaded", path.clone()),
            LinkError::Usb(m) => ("usb", m.clone()),
            LinkError::Handshake(m) => ("wifi_handshake", m.clone()),
        }
    }
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::Io(e) => write!(f, "I/O error: {e}"),
            LinkError::Timeout => write!(f, "timed out waiting for the brick"),
            LinkError::InvalidName(e) => write!(f, "invalid name: {e}"),
            LinkError::Protocol(m) => write!(f, "protocol error: {m}"),
            LinkError::System { command, status } => write!(
                f,
                "brick rejected system command 0x{command:02X}: {status:?} (0x{:02X})",
                status.code()
            ),
            LinkError::DirectFailed => write!(f, "brick reported an error for the direct command"),
            LinkError::ProgramNotLoaded { path } => write!(
                f,
                "the brick could not load {path:?} (file missing, or another program is running)"
            ),
            LinkError::Usb(m) => write!(f, "USB error: {m}"),
            LinkError::Handshake(m) => write!(f, "WiFi handshake failed: {m}"),
        }
    }
}

impl std::error::Error for LinkError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LinkError::Io(e) => Some(e),
            LinkError::InvalidName(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for LinkError {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => LinkError::Timeout,
            _ => LinkError::Io(e),
        }
    }
}

impl From<NameError> for LinkError {
    fn from(e: NameError) -> Self {
        LinkError::InvalidName(e)
    }
}

/// Crate-wide result alias.
pub type Result<T, E = LinkError> = std::result::Result<T, E>;
