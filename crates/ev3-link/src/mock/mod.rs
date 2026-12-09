//! In-process mock brick.
//!
//! [`MockBrick`] parses packets the way the firmware does (behaviour re-expressed from
//! `lms2012/c_com/c_com.c`, `c_memory.c` and `lms2012.c`):
//! - 64 file handles; a handle is only granted for a name that passes the firmware's
//!   filename check (charset, path < 84, name < 32, extension < 5, total < 120 bytes);
//! - BEGIN_DOWNLOAD creates every folder of the path, truncates the file, checks free space
//!   (`size` in KiB + 300 KiB reserve), answers `END_OF_FILE` when all bytes arrived;
//! - CONTINUE_DOWNLOAD / CONTINUE_UPLOAD with an unknown handle -> `UNKNOWN_HANDLE`;
//! - CREATE_DIR and DELETE_FILE answer `NO_PERMISSION` whenever `mkdir()` / `remove()`
//!   fail (so "already exists" and "missing file" are both `NO_PERMISSION`, not
//!   `FILE_EXITS`), DELETE_FILE paths are truncated to 59 characters like `Name[60]`;
//! - LIST_FILES lists `./`, `../`, sub-folders as `name/` and files as
//!   `<MD5> <size %08X> <name>`, split over CONTINUE_LIST_FILES;
//! - direct commands: globals live in one persistent buffer (`ComInstance.Globals`) that
//!   is NOT cleared between commands; supported opcodes are opNOP, opMOVE32_32, opFILE
//!   LOAD_IMAGE, opPROGRAM_START, opPROGRAM_STOP, opUI_READ (battery, versions),
//!   opCOM_GET GET_BRICKNAME, opSOUND TONE/BREAK. LOAD_IMAGE never fails the command
//!   (size 0 for a missing file, untouched globals when the user slot is busy), exactly
//!   like the firmware.
//!
//! Things the real firmware would do wrong or undefined (e.g. a BEGIN_DOWNLOAD path of
//! 60+ bytes overflowing a stack buffer) and features the mock does not emulate are
//! recorded in [`MockBrick::violations`], so tests can assert that list stays empty.

mod fs;
mod vm;

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use crate::error::{LinkError, Result};
use crate::files::{format_entry, FileEntry};
use crate::md5::md5_hex_upper;
use crate::protocol::{
    cmd_type, split_packet, sys, DirectCommand, SystemCommand, SystemReply, SystemStatus,
    MAX_COMMAND_GLOBALS, MAX_PACKET_SIZE,
};
use crate::transport::Transport;

use fs::{resolve, MemFs};
pub use fs::{resolve as resolve_brick_path, BRICK_CWD};

/// Number of file handles (`MAX_FILE_HANDLES`).
pub const MAX_FILE_HANDLES: usize = 64;

#[derive(Debug, Clone)]
enum HandleKind {
    Download {
        path: String,
        size: u32,
        pointer: u32,
    },
    Upload {
        data: Vec<u8>,
        pointer: usize,
    },
    List {
        text: Vec<u8>,
        pointer: usize,
    },
}

#[derive(Debug, Clone)]
struct Handle {
    kind: HandleKind,
}

/// A tone played by opSOUND TONE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tone {
    /// Volume 0..=100.
    pub volume: u8,
    /// Frequency in Hz.
    pub frequency_hz: u16,
    /// Duration in ms.
    pub duration_ms: u16,
}

/// Simulated brick: in-memory file system rooted like `/home/root/lms2012`, file handles,
/// program slot and a few fixed status values.
#[derive(Debug, Clone)]
pub struct MockBrick {
    fs: MemFs,
    handles: Vec<Option<Handle>>,
    globals: Vec<u8>,
    images: BTreeMap<i32, String>,
    next_image: i32,
    running: Option<String>,
    started: Vec<String>,
    last_tone: Option<Tone>,
    battery_voltage: f32,
    battery_level: u8,
    firmware_version: String,
    hardware_version: String,
    brick_name: String,
    sensors: [(u8, u8, f32); 4],
    motors: [(u8, i8, i32); 4],
    buttons: [bool; 6],
    program_memory: Vec<u8>,
    program_arrays: std::collections::HashMap<u16, Vec<f32>>,
    flash_kb: u64,
    violations: Vec<String>,
    packets: Vec<Vec<u8>>,
}

impl Default for MockBrick {
    fn default() -> Self {
        Self::new()
    }
}

impl MockBrick {
    /// Fresh brick: empty `../prjs` (apart from the firmware's own folders), battery
    /// 7.8 V / 80 %, firmware `V1.10E`, hardware `V0.60`, name `EV3`, ~6 MB free flash.
    pub fn new() -> Self {
        Self {
            fs: MemFs::new_brick(),
            handles: vec![None; MAX_FILE_HANDLES],
            globals: vec![0; MAX_COMMAND_GLOBALS as usize],
            images: BTreeMap::new(),
            next_image: 0x0010_0000,
            running: None,
            started: Vec::new(),
            last_tone: None,
            battery_voltage: 7.8,
            battery_level: 80,
            firmware_version: "V1.10E".into(),
            hardware_version: "V0.60".into(),
            brick_name: "EV3".into(),
            sensors: [(126, 0, 0.0); 4],
            motors: [(126, 0, 0); 4],
            buttons: [false; 6],
            program_memory: Vec::new(),
            program_arrays: Default::default(),
            flash_kb: 6 * 1024,
            violations: Vec::new(),
            packets: Vec::new(),
        }
    }

    // ------------------------------------------------------------ settings

    /// Plug a device into sensor port `port` (1..=4): type, mode and the value it reads.
    pub fn set_sensor(&mut self, port: u8, device_type: u8, mode: u8, value: f32) {
        if let Some(s) = self.sensors.get_mut(port.wrapping_sub(1) as usize) {
            *s = (device_type, mode, value);
        }
    }

    /// Hold or release a brick button (0..=5 = up, enter, down, right, left, back).
    pub fn set_button(&mut self, index: u8, pressed: bool) {
        if let Some(b) = self.buttons.get_mut(index as usize) {
            *b = pressed;
        }
    }

    /// The global variables a running user program would have (read by opMEMORY_READ).
    pub fn set_program_memory(&mut self, bytes: &[u8]) {
        self.program_memory = bytes.to_vec();
    }

    /// An array the running user program would have under `handle` (read by opARRAY).
    pub fn set_program_array(&mut self, handle: u16, items: &[f32]) {
        self.program_arrays.insert(handle, items.to_vec());
    }

    /// Mode the sensor on `port` (1..=4) is in.
    pub fn sensor_mode(&self, port: u8) -> Option<u8> {
        self.sensors.get(port.wrapping_sub(1) as usize).map(|s| s.1)
    }

    /// Plug a device into motor port `index` (0..=3 = A..D): type, speed and rotation count.
    pub fn set_motor(&mut self, index: u8, device_type: u8, speed: i8, degrees: i32) {
        if let Some(m) = self.motors.get_mut(index as usize) {
            *m = (device_type, speed, degrees);
        }
    }

    /// Set the battery values reported by GET_VBATT / GET_LBATT.
    pub fn set_battery(&mut self, voltage: f32, level_percent: u8) {
        self.battery_voltage = voltage;
        self.battery_level = level_percent;
    }

    /// Set the firmware version string.
    pub fn set_firmware_version(&mut self, version: &str) {
        self.firmware_version = version.to_string();
    }

    /// Set the brick name.
    pub fn set_brick_name(&mut self, name: &str) {
        self.brick_name = name.to_string();
    }

    /// Set the size of the user flash in KiB (free space = this minus stored files).
    pub fn set_flash_capacity_kb(&mut self, kb: u64) {
        self.flash_kb = kb;
    }

    // ----------------------------------------------------------- inspection

    /// Content of a file (`path` relative to `/home/root/lms2012/sys`, or absolute).
    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.fs.read(&resolve(path))
    }

    /// Whether `path` is a folder.
    pub fn is_dir(&self, path: &str) -> bool {
        self.fs.is_dir(&resolve(path))
    }

    /// Store a file directly (creating missing folders), e.g. to prepare a test.
    pub fn put_file(&mut self, path: &str, data: &[u8]) -> bool {
        let abs = resolve(path);
        let mut prefix = String::new();
        let parts: Vec<&str> = abs.split('/').filter(|s| !s.is_empty()).collect();
        for p in &parts[..parts.len().saturating_sub(1)] {
            prefix.push('/');
            prefix.push_str(p);
            self.fs.mkdir(&prefix);
        }
        self.fs.write(&abs, data)
    }

    /// Entries of a folder as the brick would list them (without `.` and `..`).
    pub fn entries(&self, path: &str) -> Option<Vec<FileEntry>> {
        let abs = resolve(path);
        if !self.fs.is_dir(&abs) {
            return None;
        }
        Some(
            self.fs
                .children(&abs)
                .into_iter()
                .map(|(n, d)| entry(n, d))
                .collect(),
        )
    }

    /// Absolute path of the program running in the user slot.
    pub fn running_program(&self) -> Option<&str> {
        self.running.as_deref()
    }

    /// Absolute path of the last program started (stays set after it stops).
    pub fn last_started_program(&self) -> Option<&str> {
        self.started.last().map(String::as_str)
    }

    /// Every program started, oldest first.
    pub fn started_programs(&self) -> &[String] {
        &self.started
    }

    /// Simulate the running program ending on its own.
    pub fn finish_program(&mut self) {
        self.running = None;
    }

    /// Last tone played.
    pub fn last_tone(&self) -> Option<Tone> {
        self.last_tone
    }

    /// Number of file handles in use.
    pub fn open_handles(&self) -> usize {
        self.handles.iter().filter(|h| h.is_some()).count()
    }

    /// Protocol misuse noticed so far and requests the mock does not emulate.
    pub fn violations(&self) -> &[String] {
        &self.violations
    }

    /// Every packet received, in order.
    pub fn packets(&self) -> &[Vec<u8>] {
        &self.packets
    }

    /// Forget the packet log.
    pub fn clear_packets(&mut self) {
        self.packets.clear();
    }

    // ------------------------------------------------------------ protocol

    /// Process one complete packet; returns the reply packet if one is due.
    pub fn handle_packet(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        self.packets.push(packet.to_vec());
        let (counter, ty, _) = match split_packet(packet) {
            Ok(x) => x,
            Err(e) => {
                self.violations.push(format!("malformed packet: {e}"));
                return None;
            }
        };
        match ty {
            cmd_type::SYSTEM_COMMAND_REPLY | cmd_type::SYSTEM_COMMAND_NO_REPLY => {
                let reply = match SystemCommand::decode(packet) {
                    Ok((_, _, cmd)) => self.system(counter, &cmd),
                    Err(e) => {
                        self.violations.push(format!("bad system command: {e}"));
                        let code = packet.get(5).copied().unwrap_or(0);
                        error_reply(counter, code, SystemStatus::UnknownError, vec![])
                    }
                };
                (ty == cmd_type::SYSTEM_COMMAND_REPLY).then(|| reply.encode())
            }
            cmd_type::DIRECT_COMMAND_REPLY | cmd_type::DIRECT_COMMAND_NO_REPLY => {
                let reply = match DirectCommand::decode(packet) {
                    Ok((_, _, cmd)) => self.direct(counter, &cmd),
                    Err(e) => {
                        self.violations.push(format!("bad direct command: {e}"));
                        crate::protocol::DirectReply {
                            counter,
                            error: true,
                            globals: vec![],
                        }
                    }
                };
                (ty == cmd_type::DIRECT_COMMAND_REPLY).then(|| reply.encode())
            }
            other => {
                self.violations
                    .push(format!("unknown command type 0x{other:02X}"));
                None
            }
        }
    }

    fn free_handle(&mut self, h: usize) {
        if let Some(slot) = self.handles.get_mut(h) {
            *slot = None;
        }
    }

    /// `cComGetHandle`: first free handle, if the name passes `cMemoryCheckFilename`.
    fn get_handle(&mut self, name: &str, kind: HandleKind) -> Option<usize> {
        if !firmware_filename_ok(name) {
            return None;
        }
        let h = self.handles.iter().position(Option::is_none)?;
        self.handles[h] = Some(Handle { kind });
        Some(h)
    }

    fn free_kb(&self) -> u64 {
        self.flash_kb
            .saturating_sub(self.fs.used_bytes().div_ceil(1024))
    }

    fn system(&mut self, counter: u16, cmd: &SystemCommand) -> SystemReply {
        let code = cmd.code();
        let ok = |status, payload| SystemReply {
            counter,
            error: false,
            command: code,
            status,
            payload,
        };
        let err = |status, payload| error_reply(counter, code, status, payload);
        match cmd {
            SystemCommand::BeginDownload { size, path, data } => {
                if path.len() >= 60 {
                    self.violations.push(format!(
                        "BEGIN_DOWNLOAD path of {} bytes overflows Folder[60] in c_com.c: {path}",
                        path.len()
                    ));
                }
                let placeholder = HandleKind::Download {
                    path: String::new(),
                    size: *size,
                    pointer: 0,
                };
                let Some(h) = self.get_handle(path, placeholder) else {
                    return err(SystemStatus::NoHandlesAvailable, vec![0xFF]);
                };
                let need_kb = (*size as u64).div_ceil(1024);
                if self.free_kb() < need_kb + 300 {
                    self.free_handle(h);
                    return err(SystemStatus::SizeError, vec![0xFF]);
                }
                // Create every folder along the path (failures ignored, like the firmware).
                for (i, _) in path.match_indices('/') {
                    let prefix = &path[..=i];
                    if prefix != "~/" {
                        self.fs.mkdir(&resolve(prefix));
                    }
                }
                let abs = resolve(path);
                if !self.fs.create_truncate(&abs) {
                    self.free_handle(h);
                    return err(SystemStatus::UnknownHandle, vec![0xFF]);
                }
                let mut status = SystemStatus::Success;
                let mut n = data.len();
                if n > *size as usize {
                    status = SystemStatus::SizeError;
                    n = *size as usize;
                }
                self.fs.append(&abs, &data[..n]);
                if n as u32 >= *size {
                    self.free_handle(h);
                    status = SystemStatus::EndOfFile;
                } else {
                    self.handles[h] = Some(Handle {
                        kind: HandleKind::Download {
                            path: abs,
                            size: *size,
                            pointer: n as u32,
                        },
                    });
                }
                ok(status, vec![h as u8])
            }
            SystemCommand::ContinueDownload { handle, data } => {
                let h = *handle as usize;
                match self.handles.get_mut(h).and_then(Option::as_mut) {
                    Some(Handle {
                        kind:
                            HandleKind::Download {
                                path,
                                size,
                                pointer,
                            },
                    }) => {
                        let n = data.len().min((*size - *pointer) as usize);
                        let path = path.clone();
                        *pointer += n as u32;
                        let done = *pointer >= *size;
                        self.fs.append(&path, &data[..n]);
                        if done {
                            self.free_handle(h);
                            ok(SystemStatus::EndOfFile, vec![*handle])
                        } else {
                            ok(SystemStatus::Success, vec![*handle])
                        }
                    }
                    Some(_) => {
                        self.free_handle(h);
                        err(SystemStatus::UnknownError, vec![0xFF])
                    }
                    None => err(SystemStatus::UnknownHandle, vec![0xFF]),
                }
            }
            SystemCommand::BeginUpload { max_bytes, path } => {
                let placeholder = HandleKind::Upload {
                    data: Vec::new(),
                    pointer: 0,
                };
                let Some(h) = self.get_handle(path, placeholder) else {
                    return err(SystemStatus::NoHandlesAvailable, vec![0, 0, 0, 0, 0xFF]);
                };
                let Some(file) = self.fs.read(&resolve(path)).map(<[u8]>::to_vec) else {
                    self.free_handle(h);
                    return err(SystemStatus::UnknownHandle, vec![0, 0, 0, 0, 0xFF]);
                };
                let n = (*max_bytes as usize).min(file.len());
                let mut payload = (file.len() as u32).to_le_bytes().to_vec();
                payload.push(h as u8);
                payload.extend_from_slice(&file[..n]);
                let status = if n >= file.len() {
                    self.free_handle(h);
                    SystemStatus::EndOfFile
                } else {
                    self.handles[h] = Some(Handle {
                        kind: HandleKind::Upload {
                            data: file,
                            pointer: n,
                        },
                    });
                    SystemStatus::Success
                };
                ok(status, payload)
            }
            SystemCommand::ContinueUpload { handle, max_bytes } => {
                let h = *handle as usize;
                match self.handles.get_mut(h).and_then(Option::as_mut) {
                    Some(Handle {
                        kind: HandleKind::Upload { data, pointer },
                    }) => {
                        let n = (*max_bytes as usize).min(data.len() - *pointer);
                        let mut payload = vec![*handle];
                        payload.extend_from_slice(&data[*pointer..*pointer + n]);
                        *pointer += n;
                        let done = *pointer >= data.len();
                        if done {
                            self.free_handle(h);
                        }
                        ok(
                            if done {
                                SystemStatus::EndOfFile
                            } else {
                                SystemStatus::Success
                            },
                            payload,
                        )
                    }
                    _ => err(SystemStatus::UnknownHandle, vec![0xFF]),
                }
            }
            SystemCommand::CloseFileHandle { handle } => {
                let h = *handle as usize;
                if self.handles.get(h).is_some_and(Option::is_some) {
                    self.free_handle(h);
                    ok(SystemStatus::Success, vec![*handle])
                } else {
                    err(SystemStatus::UnknownHandle, vec![*handle])
                }
            }
            SystemCommand::ListFiles { max_bytes, path } => {
                let placeholder = HandleKind::List {
                    text: Vec::new(),
                    pointer: 0,
                };
                let Some(h) = self.get_handle("ListFileHandle", placeholder) else {
                    return err(SystemStatus::UnknownError, vec![0, 0, 0, 0, 0xFF]);
                };
                let dir = resolve(truncate(path, 119));
                if !self.fs.is_dir(&dir) {
                    self.free_handle(h);
                    return err(SystemStatus::UnknownError, vec![0, 0, 0, 0, 0xFF]);
                }
                let text = self.listing(&dir);
                let total = text.len();
                let n = (*max_bytes as usize).min(total);
                let mut payload = (total as u32).to_le_bytes().to_vec();
                payload.push(h as u8);
                payload.extend_from_slice(&text[..n]);
                let status = if n >= total {
                    self.free_handle(h);
                    SystemStatus::EndOfFile
                } else {
                    self.handles[h] = Some(Handle {
                        kind: HandleKind::List { text, pointer: n },
                    });
                    SystemStatus::Success
                };
                ok(status, payload)
            }
            SystemCommand::ContinueListFiles { handle, max_bytes } => {
                let h = *handle as usize;
                match self.handles.get_mut(h).and_then(Option::as_mut) {
                    Some(Handle {
                        kind: HandleKind::List { text, pointer },
                    }) => {
                        let remaining = text.len() - *pointer;
                        let n = (*max_bytes as usize).min(remaining);
                        let mut payload = vec![*handle];
                        payload.extend_from_slice(&text[*pointer..*pointer + n]);
                        *pointer += n;
                        let done = *max_bytes as usize >= remaining || *pointer >= text.len();
                        if done {
                            self.free_handle(h);
                        }
                        ok(
                            if done {
                                SystemStatus::EndOfFile
                            } else {
                                SystemStatus::Success
                            },
                            payload,
                        )
                    }
                    _ => err(SystemStatus::UnknownError, vec![0xFF]),
                }
            }
            SystemCommand::CreateDir { path } => {
                if self.fs.mkdir(&resolve(truncate(path, 119))) {
                    ok(SystemStatus::Success, vec![])
                } else {
                    err(SystemStatus::NoPermission, vec![])
                }
            }
            SystemCommand::DeleteFile { path } => {
                if self.fs.remove(&resolve(truncate(path, 59))) {
                    ok(SystemStatus::Success, vec![])
                } else {
                    err(SystemStatus::NoPermission, vec![])
                }
            }
            SystemCommand::Other {
                code: sys::LIST_OPEN_HANDLES,
                ..
            } => {
                // The firmware's bitmap code reads `Files[].State`, which is never set, so it
                // effectively reports nothing open.
                ok(SystemStatus::Success, vec![0; MAX_FILE_HANDLES / 8 + 1])
            }
            SystemCommand::Other { code, .. } => {
                self.violations
                    .push(format!("system command 0x{code:02X} is not emulated"));
                err(SystemStatus::UnknownError, vec![])
            }
        }
    }

    /// LIST_FILES text for an existing folder: scandir entries walked from the end.
    fn listing(&self, dir: &str) -> Vec<u8> {
        let mut entries: Vec<FileEntry> = vec![
            FileEntry {
                name: ".".into(),
                is_dir: true,
                size: 0,
                md5: None,
            },
            FileEntry {
                name: "..".into(),
                is_dir: true,
                size: 0,
                md5: None,
            },
        ];
        entries.extend(self.fs.children(dir).into_iter().map(|(n, d)| entry(n, d)));
        entries
            .iter()
            .rev()
            .map(format_entry)
            .collect::<String>()
            .into_bytes()
    }
}

fn entry(name: String, data: Option<&[u8]>) -> FileEntry {
    match data {
        None => FileEntry {
            name,
            is_dir: true,
            size: 0,
            md5: None,
        },
        Some(d) => FileEntry {
            name,
            is_dir: false,
            size: d.len() as u32,
            md5: Some(md5_hex_upper(d)),
        },
    }
}

fn error_reply(counter: u16, command: u8, status: SystemStatus, payload: Vec<u8>) -> SystemReply {
    SystemReply {
        counter,
        error: true,
        command,
        status,
        payload,
    }
}

fn truncate(s: &str, max: usize) -> &str {
    if s.len() <= max {
        s
    } else {
        let mut end = max;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        &s[..end]
    }
}

/// `cMemoryCheckFilename`: charset, then path / name / extension lengths.
fn firmware_filename_ok(name: &str) -> bool {
    const PATH_SIZE: usize = 84;
    const NAME_SIZE: usize = 32;
    const EXT_SIZE: usize = 5;
    const FILENAME_SIZE: usize = 120;
    if name.len() >= FILENAME_SIZE {
        return false;
    }
    let charset_ok = name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'-' | b'.' | b'/' | b'_' | b'~'));
    if !charset_ok {
        return false;
    }
    let (path, rest) = match name.rfind('/') {
        Some(i) => (&name[..=i], &name[i + 1..]),
        None => ("", name),
    };
    let (stem, ext) = match rest.find('.') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    path.len() < PATH_SIZE && stem.len() < NAME_SIZE && ext.len() < EXT_SIZE
}

/// [`Transport`] that delivers packets to an owned [`MockBrick`].
#[derive(Debug, Clone)]
pub struct MockTransport {
    brick: MockBrick,
    replies: VecDeque<Vec<u8>>,
    max_packet: usize,
}

impl Default for MockTransport {
    fn default() -> Self {
        Self::new(MockBrick::new())
    }
}

impl MockTransport {
    /// Connect to `brick`.
    pub fn new(brick: MockBrick) -> Self {
        Self {
            brick,
            replies: VecDeque::new(),
            max_packet: MAX_PACKET_SIZE,
        }
    }

    /// The simulated brick.
    pub fn brick(&self) -> &MockBrick {
        &self.brick
    }

    /// The simulated brick, mutable.
    pub fn brick_mut(&mut self) -> &mut MockBrick {
        &mut self.brick
    }

    /// Take the simulated brick back.
    pub fn into_brick(self) -> MockBrick {
        self.brick
    }

    /// Pretend the link carries smaller packets (to exercise chunking).
    pub fn set_max_packet_size(&mut self, max: usize) {
        self.max_packet = max.max(16);
    }
}

impl Transport for MockTransport {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        split_packet(packet)?;
        if let Some(reply) = self.brick.handle_packet(packet) {
            self.replies.push_back(reply);
        }
        Ok(())
    }

    fn receive(&mut self, _timeout: Duration) -> Result<Vec<u8>> {
        self.replies.pop_front().ok_or(LinkError::Timeout)
    }

    fn max_packet_size(&self) -> usize {
        self.max_packet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_check_matches_firmware_limits() {
        assert!(firmware_filename_ok("../prjs/Demo/hello.rbf"));
        assert!(firmware_filename_ok("ListFileHandle"));
        assert!(
            !firmware_filename_ok("../prjs/Demo/hello.rbfxx"),
            "extension too long"
        );
        assert!(!firmware_filename_ok(&format!(
            "../prjs/{}.rbf",
            "n".repeat(32)
        )));
        assert!(firmware_filename_ok(&format!(
            "../prjs/{}.rbf",
            "n".repeat(31)
        )));
        assert!(!firmware_filename_ok("../prjs/a:b.rbf"));
        assert!(!firmware_filename_ok("../prjs/機.rbf"));
    }

    #[test]
    fn unknown_type_is_recorded() {
        let mut b = MockBrick::new();
        assert_eq!(b.handle_packet(&[0x03, 0x00, 0, 0, 0x42]), None);
        assert_eq!(b.violations().len(), 1);
    }
}
