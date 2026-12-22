//! High-level brick API on top of any [`Transport`].

use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use crate::direct::{self, Battery};
use crate::error::{LinkError, Result};
use crate::files::{parse_listing, FileEntry};
use crate::names::{self, NameError, MAX_SYSCMD_PATH_LEN};
use crate::protocol::{
    download_chunks, split_packet, DirectCommand, DirectReply, MessageCounter, SystemCommand,
    SystemReply, SystemStatus, BEGIN_READ_REPLY_OVERHEAD, CONTINUE_READ_REPLY_OVERHEAD,
};
use crate::transport::Transport;

/// Default time to wait for one reply.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// Magic bytes at the start of every `.rbf` image.
pub const RBF_MAGIC: &[u8; 4] = b"LEGO";

/// A connected brick. Commands are strictly sequential: each command waits for its reply
/// before the next is sent (the firmware drops commands that arrive while it is busy).
#[derive(Debug)]
pub struct Brick<T: Transport> {
    transport: T,
    counter: MessageCounter,
    timeout: Duration,
}

impl<T: Transport> Brick<T> {
    /// Wrap a transport.
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            counter: MessageCounter::default(),
            timeout: DEFAULT_TIMEOUT,
        }
    }

    /// Value the next command's message counter gets.
    pub fn next_counter(&self) -> u16 {
        self.counter.peek()
    }

    /// Continue the message counters of an earlier session on the same link.
    pub fn set_next_counter(&mut self, value: u16) {
        self.counter = MessageCounter::starting_at(value);
    }

    /// Time to wait for each reply.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Change the reply timeout.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// The underlying transport.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// The underlying transport, mutable.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Give back the transport.
    pub fn into_transport(self) -> T {
        self.transport
    }

    /// Send a packet and wait for the reply carrying the same counter (stale replies with
    /// other counters are skipped).
    fn exchange(&mut self, packet: &[u8], counter: u16) -> Result<Vec<u8>> {
        self.transport.send(packet)?;
        // A browser page has no std clock; there the caller of the transport keeps the time.
        #[cfg(not(target_arch = "wasm32"))]
        let deadline = Instant::now() + self.timeout;
        loop {
            #[cfg(not(target_arch = "wasm32"))]
            let remaining = deadline.saturating_duration_since(Instant::now());
            #[cfg(target_arch = "wasm32")]
            let remaining = self.timeout;
            if remaining.is_zero() {
                return Err(LinkError::Timeout);
            }
            let reply = self.transport.receive(remaining)?;
            let (got, _, _) = split_packet(&reply)?;
            if got == counter {
                return Ok(reply);
            }
        }
    }

    /// Send a system command and return its reply (status not checked).
    pub fn system(&mut self, cmd: &SystemCommand) -> Result<SystemReply> {
        let counter = self.counter.next_value();
        let packet = cmd.encode(counter, true)?;
        let reply = SystemReply::decode(&self.exchange(&packet, counter)?)?;
        if reply.command != cmd.code() {
            return Err(LinkError::Protocol(format!(
                "reply is for system command 0x{:02X}, expected 0x{:02X}",
                reply.command,
                cmd.code()
            )));
        }
        Ok(reply)
    }

    /// Send a system command without asking for a reply.
    pub fn system_no_reply(&mut self, cmd: &SystemCommand) -> Result<()> {
        let counter = self.counter.next_value();
        self.transport.send(&cmd.encode(counter, false)?)
    }

    /// Send a direct command and return its reply (error flag not checked).
    pub fn direct(&mut self, cmd: &DirectCommand) -> Result<DirectReply> {
        let counter = self.counter.next_value();
        let packet = cmd.encode(counter, true)?;
        let reply = DirectReply::decode(&self.exchange(&packet, counter)?)?;
        if !reply.error && reply.globals.len() < cmd.globals as usize {
            return Err(LinkError::Protocol(format!(
                "direct reply has {} global bytes, expected {}",
                reply.globals.len(),
                cmd.globals
            )));
        }
        Ok(reply)
    }

    /// Send a direct command without asking for a reply. Note: the firmware rejects a
    /// following command while this one still runs.
    pub fn direct_no_reply(&mut self, cmd: &DirectCommand) -> Result<()> {
        let counter = self.counter.next_value();
        self.transport.send(&cmd.encode(counter, false)?)
    }

    // ----------------------------------------------------------------- files

    /// Create one folder (its parent must exist).
    pub fn create_dir(&mut self, path: &str) -> Result<()> {
        check_path_len(path)?;
        self.system(&SystemCommand::CreateDir {
            path: path.to_string(),
        })?
        .ensure(&[SystemStatus::Success])
    }

    /// Delete a file (or an empty folder). A missing file is reported by the firmware as
    /// [`SystemStatus::NoPermission`].
    pub fn delete_file(&mut self, path: &str) -> Result<()> {
        check_path_len(path)?;
        self.system(&SystemCommand::DeleteFile {
            path: path.to_string(),
        })?
        .ensure(&[SystemStatus::Success])
    }

    /// Write `data` to `path` on the brick (LEGO calls this "download"). Missing folders
    /// in `path` are created by the firmware. `progress(sent, total)` is called after
    /// every chunk.
    pub fn download_file(
        &mut self,
        path: &str,
        data: &[u8],
        mut progress: impl FnMut(usize, usize),
    ) -> Result<()> {
        check_path_len(path)?;
        let size = u32::try_from(data.len())
            .map_err(|_| LinkError::Protocol("file larger than 4 GiB".into()))?;
        let total = data.len();
        let begin = self.system(&SystemCommand::BeginDownload {
            size,
            path: path.to_string(),
            data: Vec::new(),
        })?;
        begin.ensure(&[SystemStatus::Success, SystemStatus::EndOfFile])?;
        progress(0, total);
        if begin.status == SystemStatus::EndOfFile {
            return if total == 0 {
                Ok(())
            } else {
                Err(LinkError::Protocol(
                    "brick closed the file before any data was sent".into(),
                ))
            };
        }
        let handle = begin.handle()?;
        let mut sent = 0usize;
        let mut last = SystemStatus::Success;
        for chunk in download_chunks(data, self.transport.max_packet_size()) {
            let reply = self.system(&SystemCommand::ContinueDownload {
                handle,
                data: chunk.to_vec(),
            });
            let reply = match reply.and_then(|r| {
                r.ensure(&[SystemStatus::Success, SystemStatus::EndOfFile])?;
                Ok(r)
            }) {
                Ok(r) => r,
                Err(e) => {
                    let _ = self.system(&SystemCommand::CloseFileHandle { handle });
                    return Err(e);
                }
            };
            sent += chunk.len();
            last = reply.status;
            progress(sent, total);
            if last == SystemStatus::EndOfFile && sent < total {
                return Err(LinkError::Protocol(format!(
                    "brick ended the download after {sent} of {total} bytes"
                )));
            }
        }
        if last != SystemStatus::EndOfFile {
            let _ = self.system(&SystemCommand::CloseFileHandle { handle });
            return Err(LinkError::Protocol(
                "brick did not confirm the end of the file".into(),
            ));
        }
        Ok(())
    }

    /// Read a whole file from the brick (LEGO: "upload").
    pub fn read_file(&mut self, path: &str) -> Result<Vec<u8>> {
        let max = self.transport.max_packet_size();
        let first = self.system(&SystemCommand::BeginUpload {
            max_bytes: read_request(max, BEGIN_READ_REPLY_OVERHEAD),
            path: path.to_string(),
        })?;
        first.ensure(&[SystemStatus::Success, SystemStatus::EndOfFile])?;
        let total = first.total_size()? as usize;
        let mut data = first.data().to_vec();
        let mut status = first.status;
        let handle = first.handle()?;
        while status == SystemStatus::Success && data.len() < total {
            let r = self.system(&SystemCommand::ContinueUpload {
                handle,
                max_bytes: read_request(max, CONTINUE_READ_REPLY_OVERHEAD),
            })?;
            r.ensure(&[SystemStatus::Success, SystemStatus::EndOfFile])?;
            if r.data().is_empty() && r.status == SystemStatus::Success {
                return Err(LinkError::Protocol(
                    "brick sent an empty upload chunk".into(),
                ));
            }
            data.extend_from_slice(r.data());
            status = r.status;
        }
        data.truncate(total);
        Ok(data)
    }

    /// List a folder, e.g. `../prjs/` or `../prjs/MyProject`. The `.` and `..` entries the
    /// firmware always includes are removed.
    pub fn list_files(&mut self, path: &str) -> Result<Vec<FileEntry>> {
        let max = self.transport.max_packet_size();
        let first = self.system(&SystemCommand::ListFiles {
            max_bytes: read_request(max, BEGIN_READ_REPLY_OVERHEAD),
            path: path.to_string(),
        })?;
        first.ensure(&[SystemStatus::Success, SystemStatus::EndOfFile])?;
        let total = first.total_size()? as usize;
        let mut text = first.data().to_vec();
        let mut status = first.status;
        let handle = first.handle()?;
        while status == SystemStatus::Success && text.len() < total {
            let r = self.system(&SystemCommand::ContinueListFiles {
                handle,
                max_bytes: read_request(max, CONTINUE_READ_REPLY_OVERHEAD),
            })?;
            r.ensure(&[SystemStatus::Success, SystemStatus::EndOfFile])?;
            if r.data().is_empty() && r.status == SystemStatus::Success {
                return Err(LinkError::Protocol(
                    "brick sent an empty listing chunk".into(),
                ));
            }
            text.extend_from_slice(r.data());
            status = r.status;
        }
        let entries = parse_listing(&String::from_utf8_lossy(&text))?;
        Ok(entries.into_iter().filter(|e| !e.is_dot()).collect())
    }

    // -------------------------------------------------------------- programs

    /// Put a compiled program on the brick as `../prjs/<project>/<program_name>.rbf`, so
    /// it appears in the brick's file menu under the project folder. The project folder is
    /// created first ("already exists" is ignored). Returns the brick path.
    pub fn upload_program(
        &mut self,
        project: &str,
        program_name: &str,
        rbf: &[u8],
    ) -> Result<String> {
        self.upload_program_with_progress(project, program_name, rbf, |_, _| {})
    }

    /// [`upload_program`](Self::upload_program) with a `progress(sent, total)` callback.
    pub fn upload_program_with_progress(
        &mut self,
        project: &str,
        program_name: &str,
        rbf: &[u8],
        progress: impl FnMut(usize, usize),
    ) -> Result<String> {
        let dir = names::project_dir(project)?;
        let path = names::program_path(project, program_name)?;
        if !rbf.starts_with(RBF_MAGIC) {
            return Err(LinkError::Protocol(
                "not an .rbf image (missing \"LEGO\" header)".into(),
            ));
        }
        match self.create_dir(&dir) {
            Ok(()) => {}
            // The firmware answers NO_PERMISSION when mkdir fails, including "exists".
            Err(LinkError::System {
                status: SystemStatus::NoPermission | SystemStatus::FileExists,
                ..
            }) => {}
            Err(e) => return Err(e),
        }
        self.download_file(&path, rbf, progress)?;
        Ok(path)
    }

    /// Load and start a program, e.g. `../prjs/MyProject/Prog.rbf`. Fails with
    /// [`LinkError::ProgramNotLoaded`] if the brick could not load it (missing file, or a
    /// program is already running).
    pub fn run_program(&mut self, path: &str) -> Result<()> {
        let reply = self.direct(&direct::run_program_checked(path)?)?;
        reply.ensure_ok()?;
        if direct::parse_run_result(&reply.globals)? == 0 {
            return Err(LinkError::ProgramNotLoaded {
                path: path.to_string(),
            });
        }
        Ok(())
    }

    /// Stop the program running in the user slot (no error if nothing runs).
    pub fn stop_program(&mut self) -> Result<()> {
        self.direct(&direct::stop_program())?.ensure_ok()
    }

    // ----------------------------------------------------------------- info

    /// Battery voltage and level.
    pub fn battery(&mut self) -> Result<Battery> {
        let reply = self.direct(&direct::battery())?;
        reply.ensure_ok()?;
        direct::parse_battery(&reply.globals)
    }

    /// What is plugged into the eight ports, the current values and the battery (changes nothing
    /// on the brick; works while a program runs).
    pub fn ports(&mut self) -> Result<direct::PortsSnapshot> {
        let reply = self.direct(&direct::ports())?;
        reply.ensure_ok()?;
        direct::parse_ports(&reply.globals)
    }

    /// The six buttons and whether a user program runs.
    pub fn buttons(&mut self) -> Result<direct::BrickButtons> {
        let reply = self.direct(&direct::buttons())?;
        reply.ensure_ok()?;
        direct::parse_buttons(&reply.globals)
    }

    /// Versions, currents, memory, SD card, volume, sleep timer.
    pub fn system_info(&mut self) -> Result<direct::SystemInfo> {
        let reply = self.direct(&direct::system_info())?;
        reply.ensure_ok()?;
        direct::parse_system_info(&reply.globals)
    }

    /// `size` bytes of the running user program's globals from `offset` (in chunks); `None`
    /// when no program runs.
    pub fn read_globals(&mut self, offset: u32, size: u32) -> Result<Option<Vec<u8>>> {
        let mut out = Vec::with_capacity(size as usize);
        while (out.len() as u32) < size {
            let n = (size - out.len() as u32).min(direct::MEMORY_CHUNK as u32) as u16;
            let reply = self.direct(&direct::memory_read(offset + out.len() as u32, n))?;
            reply.ensure_ok()?;
            match direct::parse_memory(&reply.globals, n)? {
                Some(bytes) => out.extend_from_slice(bytes),
                None => return Ok(None),
            }
        }
        Ok(Some(out))
    }

    /// Length and first items of the running program's lists `handles` (the 2-byte values in
    /// its globals). `None` for a group of lists the brick refused (no such array: the program
    /// stopped or has not made the list yet).
    pub fn read_lists(&mut self, handles: &[u16]) -> Result<Vec<Option<direct::ListValue>>> {
        let mut out = Vec::with_capacity(handles.len());
        for group in handles.chunks(direct::LISTS_PER_COMMAND) {
            let reply = self.direct(&direct::lists(group))?;
            if reply.ensure_ok().is_ok() {
                out.extend(direct::parse_lists(&reply.globals, group.len())?.into_iter().map(Some));
            } else {
                out.extend(group.iter().map(|_| None));
            }
        }
        Ok(out)
    }

    /// Switch the sensor on `port` (0..3) to `mode`; returns its value there.
    pub fn set_sensor_mode(&mut self, port: u8, mode: u8) -> Result<f32> {
        let reply = self.direct(&direct::sensor_mode(port, mode))?;
        reply.ensure_ok()?;
        if reply.globals.len() < 4 {
            return Err(LinkError::Protocol("sensor reply too short".into()));
        }
        Ok(f32::from_le_bytes([reply.globals[0], reply.globals[1], reply.globals[2], reply.globals[3]]))
    }

    /// The LCD as 178 x 128 bytes (1 = dark). `None` when the brick does not hand its frame
    /// buffer out as a file (the firmware has no command for the screen; reading the device
    /// file is an attempt that depends on the brick's kernel).
    pub fn screen(&mut self) -> Result<Option<Vec<u8>>> {
        match self.read_file(direct::SCREEN_FILE) {
            Ok(fb) => Ok(direct::decode_screen(&fb)),
            Err(LinkError::System { .. }) | Err(LinkError::Protocol(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Firmware version string, e.g. `V1.10E`.
    pub fn firmware_version(&mut self) -> Result<String> {
        let reply = self.direct(&direct::firmware_version())?;
        reply.ensure_ok()?;
        Ok(direct::parse_string(&reply.globals))
    }

    /// Brick name as shown on its screen.
    pub fn brick_name(&mut self) -> Result<String> {
        let reply = self.direct(&direct::brick_name())?;
        reply.ensure_ok()?;
        Ok(direct::parse_string(&reply.globals))
    }

    /// Play a tone (useful to find out which brick is connected).
    pub fn play_tone(&mut self, volume: u8, frequency_hz: u16, duration_ms: u16) -> Result<()> {
        self.direct(&direct::play_tone(volume, frequency_hz, duration_ms))?
            .ensure_ok()
    }
}

/// Bytes to request so the reply fits in one packet of `max_packet` bytes.
fn read_request(max_packet: usize, overhead: usize) -> u16 {
    max_packet
        .saturating_sub(overhead)
        .clamp(1, u16::MAX as usize) as u16
}

fn check_path_len(path: &str) -> Result<()> {
    if path.is_empty() {
        return Err(LinkError::InvalidName(NameError::Empty));
    }
    if path.len() > MAX_SYSCMD_PATH_LEN {
        return Err(LinkError::InvalidName(NameError::PathTooLong {
            path: path.to_string(),
            max: MAX_SYSCMD_PATH_LEN,
        }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::DirectReply;
    use std::collections::VecDeque;

    /// Replies with a stale packet (wrong counter) before the real one.
    struct Scripted {
        sent: Vec<Vec<u8>>,
        replies: VecDeque<Vec<u8>>,
    }

    impl Transport for Scripted {
        fn send(&mut self, packet: &[u8]) -> Result<()> {
            let (counter, _, _) = split_packet(packet)?;
            self.sent.push(packet.to_vec());
            let mut stale = DirectReply {
                counter: counter.wrapping_sub(1),
                error: false,
                globals: vec![9; 16],
            };
            self.replies.push_back(stale.encode());
            stale.counter = counter;
            stale.globals = b"V1.09E\0\0\0\0\0\0\0\0\0\0".to_vec();
            self.replies.push_back(stale.encode());
            Ok(())
        }
        fn receive(&mut self, _timeout: Duration) -> Result<Vec<u8>> {
            self.replies.pop_front().ok_or(LinkError::Timeout)
        }
    }

    #[test]
    fn stale_replies_are_skipped_and_counter_advances() {
        let mut b = Brick::new(Scripted {
            sent: vec![],
            replies: VecDeque::new(),
        });
        assert_eq!(b.firmware_version().unwrap(), "V1.09E");
        assert_eq!(b.firmware_version().unwrap(), "V1.09E");
        let counters: Vec<u16> = b
            .transport()
            .sent
            .iter()
            .map(|p| u16::from_le_bytes([p[2], p[3]]))
            .collect();
        assert_eq!(counters, vec![0, 1]);
    }

    #[test]
    fn timeout_when_nothing_arrives() {
        struct Silent;
        impl Transport for Silent {
            fn send(&mut self, _: &[u8]) -> Result<()> {
                Ok(())
            }
            fn receive(&mut self, _: Duration) -> Result<Vec<u8>> {
                Err(LinkError::Timeout)
            }
        }
        let mut b = Brick::new(Silent);
        b.set_timeout(Duration::from_millis(5));
        assert!(matches!(b.battery(), Err(LinkError::Timeout)));
        assert!(matches!(
            b.delete_file(""),
            Err(LinkError::InvalidName(NameError::Empty))
        ));
    }
}
