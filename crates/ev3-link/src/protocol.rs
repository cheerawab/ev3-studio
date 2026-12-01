//! Packet layout of the EV3 communication protocol.
//!
//! Every packet (both directions, every transport) is
//!
//! ```text
//! bytes 0-1  size (u16 LE), NOT counting these two bytes
//! bytes 2-3  message counter (u16 LE); a reply echoes the counter of its command
//! byte  4    type (see [`cmd_type`])
//! byte  5..  type specific
//! ```
//!
//! Sources: LEGO "EV3 Communication Developer Kit" chapters 3 and 4, and the firmware
//! source `lms2012/c_com/c_com.h` / `c_com.c` (numbers re-expressed here).

use serde::{Deserialize, Serialize};

use crate::error::{LinkError, Result};

/// Largest packet (including the 2 size bytes) that fits into one firmware receive buffer
/// and one USB HID report (`MAX_MSG_SIZE`, `USB_CMD_IN_REP_SIZE`, `RxBuf.BufSize` in c_com).
///
/// The firmware can reassemble bigger downloads, but staying at or below this size keeps
/// every command in a single read on every transport, so this crate never exceeds it.
pub const MAX_PACKET_SIZE: usize = 1024;

/// Highest number of global (reply) bytes a direct command may reserve (`MAX_COMMAND_GLOBALS`).
pub const MAX_COMMAND_GLOBALS: u16 = 1021;
/// Highest number of local bytes a direct command may reserve (6-bit header field).
pub const MAX_COMMAND_LOCALS: u8 = 63;

/// Byte 4 of a packet: command / reply type.
pub mod cmd_type {
    /// System command, reply required.
    pub const SYSTEM_COMMAND_REPLY: u8 = 0x01;
    /// System command, no reply.
    pub const SYSTEM_COMMAND_NO_REPLY: u8 = 0x81;
    /// System command reply OK.
    pub const SYSTEM_REPLY: u8 = 0x03;
    /// System command reply error.
    pub const SYSTEM_REPLY_ERROR: u8 = 0x05;
    /// Direct command, reply required.
    pub const DIRECT_COMMAND_REPLY: u8 = 0x00;
    /// Direct command, no reply.
    pub const DIRECT_COMMAND_NO_REPLY: u8 = 0x80;
    /// Direct command reply OK.
    pub const DIRECT_REPLY: u8 = 0x02;
    /// Direct command reply error.
    pub const DIRECT_REPLY_ERROR: u8 = 0x04;
}

/// Byte 5 of a system command: which system command.
pub mod sys {
    /// Begin file download (host -> brick).
    pub const BEGIN_DOWNLOAD: u8 = 0x92;
    /// Continue file download.
    pub const CONTINUE_DOWNLOAD: u8 = 0x93;
    /// Begin file upload (brick -> host).
    pub const BEGIN_UPLOAD: u8 = 0x94;
    /// Continue file upload.
    pub const CONTINUE_UPLOAD: u8 = 0x95;
    /// Begin reading a file that may still be written.
    pub const BEGIN_GETFILE: u8 = 0x96;
    /// Continue reading such a file.
    pub const CONTINUE_GETFILE: u8 = 0x97;
    /// Close a file handle.
    pub const CLOSE_FILEHANDLE: u8 = 0x98;
    /// List files of a folder.
    pub const LIST_FILES: u8 = 0x99;
    /// Continue a folder listing.
    pub const CONTINUE_LIST_FILES: u8 = 0x9A;
    /// Create a folder.
    pub const CREATE_DIR: u8 = 0x9B;
    /// Delete a file (or empty folder).
    pub const DELETE_FILE: u8 = 0x9C;
    /// List open handles.
    pub const LIST_OPEN_HANDLES: u8 = 0x9D;
    /// Write to a mailbox.
    pub const WRITEMAILBOX: u8 = 0x9E;
    /// Transfer trusted Bluetooth PIN (USB only).
    pub const BLUETOOTHPIN: u8 = 0x9F;
    /// Reboot into firmware update mode.
    pub const ENTERFWUPDATE: u8 = 0xA0;
}

/// Fixed bytes (size + counter + type + command + handle) in front of CONTINUE_DOWNLOAD data.
pub const CONTINUE_DOWNLOAD_OVERHEAD: usize = 7;
/// Bytes in front of the data of a BEGIN_UPLOAD / LIST_FILES reply.
pub const BEGIN_READ_REPLY_OVERHEAD: usize = 12;
/// Bytes in front of the data of a CONTINUE_UPLOAD / CONTINUE_LIST_FILES reply.
pub const CONTINUE_READ_REPLY_OVERHEAD: usize = 8;

/// Data bytes per CONTINUE_DOWNLOAD so that each packet is at most `max_packet` bytes.
pub fn download_chunk_size(max_packet: usize) -> usize {
    max_packet.saturating_sub(CONTINUE_DOWNLOAD_OVERHEAD).max(1)
}

/// Split file contents into CONTINUE_DOWNLOAD payloads for a transport whose largest
/// packet is `max_packet` bytes.
pub fn download_chunks(data: &[u8], max_packet: usize) -> std::slice::Chunks<'_, u8> {
    data.chunks(download_chunk_size(max_packet))
}

/// Status byte of a system reply (`SUCCESS` ... `ILLEGAL_CONNECTION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SystemStatus {
    /// 0x00
    Success,
    /// 0x01
    UnknownHandle,
    /// 0x02
    HandleNotReady,
    /// 0x03
    CorruptFile,
    /// 0x04
    NoHandlesAvailable,
    /// 0x05 (the firmware also uses this for "folder already exists" and "file not found on delete")
    NoPermission,
    /// 0x06
    IllegalPath,
    /// 0x07 (`FILE_EXITS` in LEGO's headers)
    FileExists,
    /// 0x08 – normal end of a transfer, not an error
    EndOfFile,
    /// 0x09
    SizeError,
    /// 0x0A
    UnknownError,
    /// 0x0B
    IllegalFilename,
    /// 0x0C
    IllegalConnection,
    /// Any other value.
    Other(u8),
}

impl SystemStatus {
    /// Decode a status byte.
    pub fn from_code(code: u8) -> Self {
        match code {
            0x00 => Self::Success,
            0x01 => Self::UnknownHandle,
            0x02 => Self::HandleNotReady,
            0x03 => Self::CorruptFile,
            0x04 => Self::NoHandlesAvailable,
            0x05 => Self::NoPermission,
            0x06 => Self::IllegalPath,
            0x07 => Self::FileExists,
            0x08 => Self::EndOfFile,
            0x09 => Self::SizeError,
            0x0A => Self::UnknownError,
            0x0B => Self::IllegalFilename,
            0x0C => Self::IllegalConnection,
            other => Self::Other(other),
        }
    }

    /// Encode as status byte.
    pub fn code(self) -> u8 {
        match self {
            Self::Success => 0x00,
            Self::UnknownHandle => 0x01,
            Self::HandleNotReady => 0x02,
            Self::CorruptFile => 0x03,
            Self::NoHandlesAvailable => 0x04,
            Self::NoPermission => 0x05,
            Self::IllegalPath => 0x06,
            Self::FileExists => 0x07,
            Self::EndOfFile => 0x08,
            Self::SizeError => 0x09,
            Self::UnknownError => 0x0A,
            Self::IllegalFilename => 0x0B,
            Self::IllegalConnection => 0x0C,
            Self::Other(c) => c,
        }
    }
}

/// Running message counter ("forth running counter" in the dev kit). Wraps at 0xFFFF.
#[derive(Debug, Clone, Default)]
pub struct MessageCounter {
    next: u16,
}

impl MessageCounter {
    /// Counter whose first value is `start`.
    pub fn starting_at(start: u16) -> Self {
        Self { next: start }
    }

    /// Return the current value and advance.
    pub fn next_value(&mut self) -> u16 {
        let v = self.next;
        self.next = self.next.wrapping_add(1);
        v
    }

    /// Value the next call to [`next_value`](Self::next_value) returns.
    pub fn peek(&self) -> u16 {
        self.next
    }
}

/// Prefix `body` (type byte onwards) with size and counter.
pub fn frame(counter: u16, body: &[u8]) -> Result<Vec<u8>> {
    let size = body.len() + 2;
    if size > u16::MAX as usize {
        return Err(LinkError::Protocol(format!(
            "packet too large ({size} bytes)"
        )));
    }
    let mut out = Vec::with_capacity(size + 2);
    out.extend_from_slice(&(size as u16).to_le_bytes());
    out.extend_from_slice(&counter.to_le_bytes());
    out.extend_from_slice(body);
    Ok(out)
}

/// Check the size prefix and split a packet into (counter, type, rest-after-type).
pub fn split_packet(packet: &[u8]) -> Result<(u16, u8, &[u8])> {
    if packet.len() < 5 {
        return Err(LinkError::Protocol(format!(
            "packet too short ({} bytes)",
            packet.len()
        )));
    }
    let size = u16::from_le_bytes([packet[0], packet[1]]) as usize;
    if size + 2 != packet.len() {
        return Err(LinkError::Protocol(format!(
            "size field says {size} but packet has {} bytes after it",
            packet.len() - 2
        )));
    }
    let counter = u16::from_le_bytes([packet[2], packet[3]]);
    Ok((counter, packet[4], &packet[5..]))
}

fn push_cstr(out: &mut Vec<u8>, s: &str) -> Result<()> {
    if s.as_bytes().contains(&0) {
        return Err(LinkError::Protocol("path contains a NUL byte".into()));
    }
    out.extend_from_slice(s.as_bytes());
    out.push(0);
    Ok(())
}

/// Read a zero-terminated string; returns (string, bytes after the terminator).
fn take_cstr(bytes: &[u8]) -> Result<(String, &[u8])> {
    let end = bytes
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| LinkError::Protocol("string is not zero terminated".into()))?;
    Ok((
        String::from_utf8_lossy(&bytes[..end]).into_owned(),
        &bytes[end + 1..],
    ))
}

fn need(bytes: &[u8], n: usize, what: &str) -> Result<()> {
    if bytes.len() < n {
        Err(LinkError::Protocol(format!(
            "{what}: expected {n} bytes, got {}",
            bytes.len()
        )))
    } else {
        Ok(())
    }
}

/// A system command (dev kit chapter 3). Paths are relative to `/home/root/lms2012/sys`
/// on the brick unless absolute, e.g. `../prjs/MyProject/Prog.rbf`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemCommand {
    /// Start writing a file of `size` bytes. `data` may carry the first bytes (normally empty).
    BeginDownload {
        /// Total file size.
        size: u32,
        /// Destination path.
        path: String,
        /// Optional first data bytes.
        data: Vec<u8>,
    },
    /// Next bytes of a download.
    ContinueDownload {
        /// Handle from the BEGIN_DOWNLOAD reply.
        handle: u8,
        /// Data bytes.
        data: Vec<u8>,
    },
    /// Start reading a file from the brick.
    BeginUpload {
        /// Bytes wanted in the first reply.
        max_bytes: u16,
        /// File path.
        path: String,
    },
    /// Continue reading a file from the brick.
    ContinueUpload {
        /// Handle from the BEGIN_UPLOAD reply.
        handle: u8,
        /// Bytes wanted in this reply.
        max_bytes: u16,
    },
    /// Close a handle. (The dev kit shows a hash after the handle; the firmware ignores it,
    /// so it is not sent.)
    CloseFileHandle {
        /// Handle to close.
        handle: u8,
    },
    /// List a folder.
    ListFiles {
        /// Bytes of listing wanted in the first reply.
        max_bytes: u16,
        /// Folder path.
        path: String,
    },
    /// Continue a folder listing.
    ContinueListFiles {
        /// Handle from the LIST_FILES reply.
        handle: u8,
        /// Bytes wanted in this reply.
        max_bytes: u16,
    },
    /// Create one folder (parent must exist).
    CreateDir {
        /// Folder path.
        path: String,
    },
    /// Delete a file or an empty folder.
    DeleteFile {
        /// Path.
        path: String,
    },
    /// Any other system command, sent verbatim.
    Other {
        /// System command code.
        code: u8,
        /// Bytes after the code.
        payload: Vec<u8>,
    },
}

impl SystemCommand {
    /// System command code (byte 5).
    pub fn code(&self) -> u8 {
        match self {
            Self::BeginDownload { .. } => sys::BEGIN_DOWNLOAD,
            Self::ContinueDownload { .. } => sys::CONTINUE_DOWNLOAD,
            Self::BeginUpload { .. } => sys::BEGIN_UPLOAD,
            Self::ContinueUpload { .. } => sys::CONTINUE_UPLOAD,
            Self::CloseFileHandle { .. } => sys::CLOSE_FILEHANDLE,
            Self::ListFiles { .. } => sys::LIST_FILES,
            Self::ContinueListFiles { .. } => sys::CONTINUE_LIST_FILES,
            Self::CreateDir { .. } => sys::CREATE_DIR,
            Self::DeleteFile { .. } => sys::DELETE_FILE,
            Self::Other { code, .. } => *code,
        }
    }

    /// Bytes after the command code.
    fn payload(&self) -> Result<Vec<u8>> {
        let mut p = Vec::new();
        match self {
            Self::BeginDownload { size, path, data } => {
                p.extend_from_slice(&size.to_le_bytes());
                push_cstr(&mut p, path)?;
                p.extend_from_slice(data);
            }
            Self::ContinueDownload { handle, data } => {
                p.push(*handle);
                p.extend_from_slice(data);
            }
            Self::BeginUpload { max_bytes, path } | Self::ListFiles { max_bytes, path } => {
                p.extend_from_slice(&max_bytes.to_le_bytes());
                push_cstr(&mut p, path)?;
            }
            Self::ContinueUpload { handle, max_bytes }
            | Self::ContinueListFiles { handle, max_bytes } => {
                p.push(*handle);
                p.extend_from_slice(&max_bytes.to_le_bytes());
            }
            Self::CloseFileHandle { handle } => p.push(*handle),
            Self::CreateDir { path } | Self::DeleteFile { path } => push_cstr(&mut p, path)?,
            Self::Other { payload, .. } => p.extend_from_slice(payload),
        }
        Ok(p)
    }

    /// Encode a complete packet. `reply = false` uses type 0x81 (no reply).
    pub fn encode(&self, counter: u16, reply: bool) -> Result<Vec<u8>> {
        let mut body = vec![
            if reply {
                cmd_type::SYSTEM_COMMAND_REPLY
            } else {
                cmd_type::SYSTEM_COMMAND_NO_REPLY
            },
            self.code(),
        ];
        body.extend_from_slice(&self.payload()?);
        frame(counter, &body)
    }

    /// Decode a complete packet; returns (counter, reply wanted, command).
    pub fn decode(packet: &[u8]) -> Result<(u16, bool, SystemCommand)> {
        let (counter, ty, rest) = split_packet(packet)?;
        let reply = match ty {
            cmd_type::SYSTEM_COMMAND_REPLY => true,
            cmd_type::SYSTEM_COMMAND_NO_REPLY => false,
            other => {
                return Err(LinkError::Protocol(format!(
                    "not a system command (type 0x{other:02X})"
                )))
            }
        };
        need(rest, 1, "system command")?;
        let code = rest[0];
        let p = &rest[1..];
        let u16_at = |p: &[u8], i: usize| u16::from_le_bytes([p[i], p[i + 1]]);
        let cmd = match code {
            sys::BEGIN_DOWNLOAD => {
                need(p, 5, "BEGIN_DOWNLOAD")?;
                let size = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                let (path, data) = take_cstr(&p[4..])?;
                Self::BeginDownload {
                    size,
                    path,
                    data: data.to_vec(),
                }
            }
            sys::CONTINUE_DOWNLOAD => {
                need(p, 1, "CONTINUE_DOWNLOAD")?;
                Self::ContinueDownload {
                    handle: p[0],
                    data: p[1..].to_vec(),
                }
            }
            sys::BEGIN_UPLOAD | sys::LIST_FILES => {
                need(p, 3, "BEGIN_UPLOAD/LIST_FILES")?;
                let max_bytes = u16_at(p, 0);
                let (path, _) = take_cstr(&p[2..])?;
                if code == sys::BEGIN_UPLOAD {
                    Self::BeginUpload { max_bytes, path }
                } else {
                    Self::ListFiles { max_bytes, path }
                }
            }
            sys::CONTINUE_UPLOAD | sys::CONTINUE_LIST_FILES => {
                need(p, 3, "CONTINUE_UPLOAD/CONTINUE_LIST_FILES")?;
                let (handle, max_bytes) = (p[0], u16_at(p, 1));
                if code == sys::CONTINUE_UPLOAD {
                    Self::ContinueUpload { handle, max_bytes }
                } else {
                    Self::ContinueListFiles { handle, max_bytes }
                }
            }
            sys::CLOSE_FILEHANDLE => {
                need(p, 1, "CLOSE_FILEHANDLE")?;
                Self::CloseFileHandle { handle: p[0] }
            }
            sys::CREATE_DIR => Self::CreateDir {
                path: take_cstr(p)?.0,
            },
            sys::DELETE_FILE => Self::DeleteFile {
                path: take_cstr(p)?.0,
            },
            other => Self::Other {
                code: other,
                payload: p.to_vec(),
            },
        };
        Ok((counter, reply, cmd))
    }
}

/// A decoded system reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemReply {
    /// Echoed message counter.
    pub counter: u16,
    /// `true` when the type byte was `SYSTEM_REPLY_ERROR` (0x05).
    pub error: bool,
    /// System command this answers.
    pub command: u8,
    /// Status byte.
    pub status: SystemStatus,
    /// Bytes after the status byte.
    pub payload: Vec<u8>,
}

impl SystemReply {
    /// Decode a complete packet.
    pub fn decode(packet: &[u8]) -> Result<Self> {
        let (counter, ty, rest) = split_packet(packet)?;
        let error = match ty {
            cmd_type::SYSTEM_REPLY => false,
            cmd_type::SYSTEM_REPLY_ERROR => true,
            other => {
                return Err(LinkError::Protocol(format!(
                    "not a system reply (type 0x{other:02X})"
                )))
            }
        };
        need(rest, 2, "system reply")?;
        Ok(Self {
            counter,
            error,
            command: rest[0],
            status: SystemStatus::from_code(rest[1]),
            payload: rest[2..].to_vec(),
        })
    }

    /// Encode as a complete packet (used by the mock brick).
    pub fn encode(&self) -> Vec<u8> {
        let mut body = vec![
            if self.error {
                cmd_type::SYSTEM_REPLY_ERROR
            } else {
                cmd_type::SYSTEM_REPLY
            },
            self.command,
            self.status.code(),
        ];
        body.extend_from_slice(&self.payload);
        frame(self.counter, &body).expect("system reply larger than 64 KiB")
    }

    /// Fail with [`LinkError::System`] unless the reply type is OK and the status is one of `allowed`.
    pub fn ensure(&self, allowed: &[SystemStatus]) -> Result<()> {
        if self.error || !allowed.contains(&self.status) {
            Err(LinkError::System {
                command: self.command,
                status: self.status,
            })
        } else {
            Ok(())
        }
    }

    /// Whether the payload starts with a 4-byte size (BEGIN_UPLOAD, BEGIN/CONTINUE_GETFILE, LIST_FILES).
    fn has_size_field(&self) -> bool {
        matches!(
            self.command,
            sys::BEGIN_UPLOAD | sys::BEGIN_GETFILE | sys::CONTINUE_GETFILE | sys::LIST_FILES
        )
    }

    /// File handle carried by the reply.
    pub fn handle(&self) -> Result<u8> {
        let idx = if self.has_size_field() { 4 } else { 0 };
        self.payload.get(idx).copied().ok_or_else(|| {
            LinkError::Protocol(format!("reply to 0x{:02X} has no handle", self.command))
        })
    }

    /// Total file / list size (BEGIN_UPLOAD, LIST_FILES, GETFILE replies only).
    pub fn total_size(&self) -> Result<u32> {
        if !self.has_size_field() || self.payload.len() < 4 {
            return Err(LinkError::Protocol(format!(
                "reply to 0x{:02X} has no size field",
                self.command
            )));
        }
        let p = &self.payload;
        Ok(u32::from_le_bytes([p[0], p[1], p[2], p[3]]))
    }

    /// Data bytes (upload / listing replies); empty for other replies.
    pub fn data(&self) -> &[u8] {
        let start = if self.has_size_field() {
            5
        } else if matches!(
            self.command,
            sys::CONTINUE_UPLOAD | sys::CONTINUE_LIST_FILES
        ) {
            1
        } else {
            return &[];
        };
        self.payload.get(start..).unwrap_or(&[])
    }
}

/// A direct command: a tiny byte-code program executed by the brick's VM (dev kit chapter 4).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DirectCommand {
    /// Global bytes reserved; they come back in the reply.
    pub globals: u16,
    /// Local bytes reserved (scratch space).
    pub locals: u8,
    /// Byte codes.
    pub code: Vec<u8>,
}

impl DirectCommand {
    /// Build a direct command.
    pub fn new(globals: u16, locals: u8, code: Vec<u8>) -> Self {
        Self {
            globals,
            locals,
            code,
        }
    }

    /// The two allocation bytes: `gggggggg` then `llllllgg` (10 bits globals, 6 bits locals).
    pub fn header(&self) -> [u8; 2] {
        [
            (self.globals & 0xFF) as u8,
            ((self.locals & 0x3F) << 2) | ((self.globals >> 8) & 0x03) as u8,
        ]
    }

    /// Encode a complete packet. `reply = false` uses type 0x80 (no reply).
    pub fn encode(&self, counter: u16, reply: bool) -> Result<Vec<u8>> {
        if self.globals > MAX_COMMAND_GLOBALS {
            return Err(LinkError::Protocol(format!(
                "{} global bytes requested, the brick allows {MAX_COMMAND_GLOBALS}",
                self.globals
            )));
        }
        if self.locals > MAX_COMMAND_LOCALS {
            return Err(LinkError::Protocol(format!(
                "{} local bytes requested, the header allows {MAX_COMMAND_LOCALS}",
                self.locals
            )));
        }
        if self.code.is_empty() || self.code.len() > MAX_PACKET_SIZE - 7 {
            return Err(LinkError::Protocol(format!(
                "direct command byte code must be 1..={} bytes, got {}",
                MAX_PACKET_SIZE - 7,
                self.code.len()
            )));
        }
        let mut body = Vec::with_capacity(self.code.len() + 3);
        body.push(if reply {
            cmd_type::DIRECT_COMMAND_REPLY
        } else {
            cmd_type::DIRECT_COMMAND_NO_REPLY
        });
        body.extend_from_slice(&self.header());
        body.extend_from_slice(&self.code);
        frame(counter, &body)
    }

    /// Decode a complete packet; returns (counter, reply wanted, command).
    pub fn decode(packet: &[u8]) -> Result<(u16, bool, DirectCommand)> {
        let (counter, ty, rest) = split_packet(packet)?;
        let reply = match ty {
            cmd_type::DIRECT_COMMAND_REPLY => true,
            cmd_type::DIRECT_COMMAND_NO_REPLY => false,
            other => {
                return Err(LinkError::Protocol(format!(
                    "not a direct command (type 0x{other:02X})"
                )))
            }
        };
        need(rest, 2, "direct command header")?;
        let alloc = u16::from_le_bytes([rest[0], rest[1]]);
        Ok((
            counter,
            reply,
            DirectCommand {
                globals: alloc & 0x3FF,
                locals: ((alloc >> 10) & 0x3F) as u8,
                code: rest[2..].to_vec(),
            },
        ))
    }
}

/// A decoded direct reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectReply {
    /// Echoed message counter.
    pub counter: u16,
    /// `true` for `DIRECT_REPLY_ERROR` (0x04).
    pub error: bool,
    /// Content of the reserved global variables.
    pub globals: Vec<u8>,
}

impl DirectReply {
    /// Decode a complete packet.
    pub fn decode(packet: &[u8]) -> Result<Self> {
        let (counter, ty, rest) = split_packet(packet)?;
        let error = match ty {
            cmd_type::DIRECT_REPLY => false,
            cmd_type::DIRECT_REPLY_ERROR => true,
            other => {
                return Err(LinkError::Protocol(format!(
                    "not a direct reply (type 0x{other:02X})"
                )))
            }
        };
        Ok(Self {
            counter,
            error,
            globals: rest.to_vec(),
        })
    }

    /// Encode as a complete packet (used by the mock brick).
    pub fn encode(&self) -> Vec<u8> {
        let mut body = vec![if self.error {
            cmd_type::DIRECT_REPLY_ERROR
        } else {
            cmd_type::DIRECT_REPLY
        }];
        body.extend_from_slice(&self.globals);
        frame(self.counter, &body).expect("direct reply larger than 64 KiB")
    }

    /// Fail with [`LinkError::DirectFailed`] for an error reply.
    pub fn ensure_ok(&self) -> Result<()> {
        if self.error {
            Err(LinkError::DirectFailed)
        } else {
            Ok(())
        }
    }
}

/// Any reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Reply to a system command.
    System(SystemReply),
    /// Reply to a direct command.
    Direct(DirectReply),
}

impl Reply {
    /// Decode a complete reply packet of either kind.
    pub fn decode(packet: &[u8]) -> Result<Self> {
        let (_, ty, _) = split_packet(packet)?;
        match ty {
            cmd_type::SYSTEM_REPLY | cmd_type::SYSTEM_REPLY_ERROR => {
                SystemReply::decode(packet).map(Reply::System)
            }
            cmd_type::DIRECT_REPLY | cmd_type::DIRECT_REPLY_ERROR => {
                DirectReply::decode(packet).map(Reply::Direct)
            }
            other => Err(LinkError::Protocol(format!(
                "unknown reply type 0x{other:02X}"
            ))),
        }
    }

    /// Echoed counter.
    pub fn counter(&self) -> u16 {
        match self {
            Reply::System(r) => r.counter,
            Reply::Direct(r) => r.counter,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_packs_globals_and_locals() {
        assert_eq!(DirectCommand::new(8, 0, vec![1]).header(), [0x08, 0x00]);
        // c_com.h opPROGRAM_START example: 8 locals -> 0x00 0x20
        assert_eq!(DirectCommand::new(0, 8, vec![1]).header(), [0x00, 0x20]);
        assert_eq!(DirectCommand::new(1021, 63, vec![1]).header(), [0xFD, 0xFF]);
        let enc = DirectCommand::new(0x2FF, 5, vec![1])
            .encode(7, true)
            .unwrap();
        let (c, r, d) = DirectCommand::decode(&enc).unwrap();
        assert_eq!((c, r, d.globals, d.locals), (7, true, 0x2FF, 5));
    }

    #[test]
    fn direct_limits_are_enforced() {
        assert!(DirectCommand::new(1022, 0, vec![1])
            .encode(0, true)
            .is_err());
        assert!(DirectCommand::new(0, 64, vec![1]).encode(0, true).is_err());
        assert!(DirectCommand::new(0, 0, vec![]).encode(0, true).is_err());
        assert!(DirectCommand::new(0, 0, vec![1; 1018])
            .encode(0, true)
            .is_err());
        assert_eq!(
            DirectCommand::new(0, 0, vec![1; 1017])
                .encode(0, true)
                .unwrap()
                .len(),
            1024
        );
    }

    #[test]
    fn status_codes_round_trip() {
        for c in 0..=0x0Du8 {
            assert_eq!(SystemStatus::from_code(c).code(), c);
        }
        assert_eq!(SystemStatus::from_code(0x07), SystemStatus::FileExists);
    }

    #[test]
    fn counter_wraps() {
        let mut c = MessageCounter::starting_at(0xFFFF);
        assert_eq!(c.next_value(), 0xFFFF);
        assert_eq!(c.next_value(), 0);
    }

    #[test]
    fn system_commands_round_trip() {
        let cmds = vec![
            SystemCommand::BeginDownload {
                size: 5,
                path: "../prjs/a/b.rbf".into(),
                data: vec![],
            },
            SystemCommand::ContinueDownload {
                handle: 3,
                data: vec![1, 2, 3],
            },
            SystemCommand::BeginUpload {
                max_bytes: 1012,
                path: "x".into(),
            },
            SystemCommand::ContinueUpload {
                handle: 1,
                max_bytes: 1016,
            },
            SystemCommand::CloseFileHandle { handle: 9 },
            SystemCommand::ListFiles {
                max_bytes: 1012,
                path: "../prjs/".into(),
            },
            SystemCommand::ContinueListFiles {
                handle: 2,
                max_bytes: 100,
            },
            SystemCommand::CreateDir {
                path: "../prjs/p".into(),
            },
            SystemCommand::DeleteFile {
                path: "../prjs/p/q.rbf".into(),
            },
            SystemCommand::Other {
                code: 0x9D,
                payload: vec![],
            },
        ];
        for (i, c) in cmds.into_iter().enumerate() {
            let enc = c.encode(i as u16, i % 2 == 0).unwrap();
            assert_eq!(
                SystemCommand::decode(&enc).unwrap(),
                (i as u16, i % 2 == 0, c)
            );
        }
    }

    #[test]
    fn nul_in_path_is_rejected() {
        let c = SystemCommand::CreateDir {
            path: "a\0b".into(),
        };
        assert!(c.encode(0, true).is_err());
    }

    #[test]
    fn bad_size_prefix_is_rejected() {
        assert!(split_packet(&[0x05, 0x00, 0, 0, 3, 0x9B]).is_err());
        assert!(split_packet(&[0x03, 0x00, 0, 0]).is_err());
    }

    #[test]
    fn reply_accessors() {
        // LIST_FILES reply: status, size u32, handle, data
        let r = SystemReply {
            counter: 1,
            error: false,
            command: sys::LIST_FILES,
            status: SystemStatus::EndOfFile,
            payload: vec![3, 0, 0, 0, 0, b'a', b'/', b'\n'],
        };
        let back = SystemReply::decode(&r.encode()).unwrap();
        assert_eq!(back, r);
        assert_eq!(back.total_size().unwrap(), 3);
        assert_eq!(back.handle().unwrap(), 0);
        assert_eq!(back.data(), b"a/\n");
        let c = SystemReply {
            command: sys::CONTINUE_LIST_FILES,
            payload: vec![4, b'x'],
            ..r
        };
        assert_eq!(c.handle().unwrap(), 4);
        assert_eq!(c.data(), b"x");
        assert!(c.total_size().is_err());
    }

    #[test]
    fn chunk_size_fits_one_packet() {
        assert_eq!(download_chunk_size(MAX_PACKET_SIZE), 1017);
        let data = vec![0u8; 5 * 1024];
        let chunks: Vec<_> = download_chunks(&data, MAX_PACKET_SIZE).collect();
        assert_eq!(chunks.len(), 6);
        assert!(chunks
            .iter()
            .all(|c| c.len() + CONTINUE_DOWNLOAD_OVERHEAD <= MAX_PACKET_SIZE));
    }
}
