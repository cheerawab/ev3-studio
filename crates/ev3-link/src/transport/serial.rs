//! Bluetooth (SPP virtual serial port) transport, or any blocking byte stream.
//!
//! The operating system pairs the brick and exposes a serial device, e.g.
//! `/dev/cu.EV3-SerialPort` / `/dev/tty.EV3-SerialPort` on macOS or `\\.\COM5` on
//! Windows. The device is opened as a plain file; no extra crates are needed, so this
//! transport is always compiled (the `bluetooth` feature is currently a no-op).
//!
//! Reads happen on a helper thread that reads exactly one packet per request
//! (2 size bytes, then the rest), so a timeout never splits a packet. If a receive
//! times out, the outstanding read stays pending and its packet is delivered by the next
//! `receive` call.
//!
//! UNTESTED on real hardware. Known risks:
//! - Unix: tty line discipline must be raw; [`SerialTransport::open`] runs `stty raw -echo`
//!   on the open device (`stty -f` on macOS/BSD, `stty -F` on Linux).
//! - macOS: opening `/dev/tty.*` may wait for carrier detect; prefer `/dev/cu.*`.
//! - Windows: a COM handle does synchronous I/O, so after a timeout a pending read can
//!   block the next write until the brick sends something; reconnect after timeouts.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use super::{read_frame, Transport};
use crate::error::{LinkError, Result};

/// Packet transport over a blocking byte stream.
pub struct SerialTransport {
    writer: Box<dyn Write + Send>,
    requests: Sender<()>,
    replies: Receiver<std::io::Result<Vec<u8>>>,
    pending: bool,
}

impl std::fmt::Debug for SerialTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SerialTransport")
            .field("pending", &self.pending)
            .finish_non_exhaustive()
    }
}

impl SerialTransport {
    /// Open a serial device path (Bluetooth SPP port of a paired brick).
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        #[cfg(unix)]
        make_raw(path)?;
        let reader = file.try_clone()?;
        Ok(Self::from_parts(reader, file))
    }

    /// Build from any reader / writer pair (e.g. two halves of a socket, or test doubles).
    pub fn from_parts<R, W>(reader: R, writer: W) -> Self
    where
        R: Read + Send + 'static,
        W: Write + Send + 'static,
    {
        let (req_tx, req_rx) = mpsc::channel::<()>();
        let (rep_tx, rep_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = reader;
            for () in req_rx {
                let result = read_frame(&mut reader);
                let failed = result.is_err();
                if rep_tx.send(result).is_err() || failed {
                    break;
                }
            }
        });
        Self {
            writer: Box::new(writer),
            requests: req_tx,
            replies: rep_rx,
            pending: false,
        }
    }
}

#[cfg(unix)]
fn make_raw(path: &Path) -> Result<()> {
    let flag = if cfg!(target_os = "linux") {
        "-F"
    } else {
        "-f"
    };
    let status = std::process::Command::new("stty")
        .arg(flag)
        .arg(path)
        .args(["raw", "-echo"])
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(LinkError::Io(std::io::Error::other(format!(
            "stty could not switch {} to raw mode",
            path.display()
        ))))
    }
}

impl Transport for SerialTransport {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        self.writer.write_all(packet)?;
        self.writer.flush()?;
        Ok(())
    }

    fn receive(&mut self, timeout: Duration) -> Result<Vec<u8>> {
        if !self.pending {
            self.requests
                .send(())
                .map_err(|_| LinkError::Io(std::io::Error::other("serial reader stopped")))?;
            self.pending = true;
        }
        match self.replies.recv_timeout(timeout) {
            Ok(result) => {
                self.pending = false;
                Ok(result?)
            }
            Err(RecvTimeoutError::Timeout) => Err(LinkError::Timeout),
            Err(RecvTimeoutError::Disconnected) => {
                self.pending = false;
                Err(LinkError::Io(std::io::Error::other(
                    "serial reader stopped",
                )))
            }
        }
    }
}

/// Convenience: open a serial device and return it as a boxed transport.
pub fn open_serial(path: impl AsRef<Path>) -> Result<SerialTransport> {
    SerialTransport::open(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct SharedVec(Arc<Mutex<Vec<u8>>>);
    impl Write for SharedVec {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn transport_is_send() {
        fn is_send<T: Send>() {}
        is_send::<SerialTransport>();
    }

    #[test]
    fn frames_in_and_out() {
        let incoming = vec![
            0x03, 0x00, 0x01, 0x00, 0x02, 0x05, 0x00, 0x02, 0x00, 0x04, 0xAA, 0xBB,
        ];
        let out = SharedVec::default();
        let mut t = SerialTransport::from_parts(Cursor::new(incoming), out.clone());
        t.send(&[0x01, 0x00, 0x09]).unwrap();
        assert_eq!(*out.0.lock().unwrap(), vec![0x01, 0x00, 0x09]);
        let to = Duration::from_secs(2);
        assert_eq!(t.receive(to).unwrap(), vec![0x03, 0x00, 0x01, 0x00, 0x02]);
        assert_eq!(
            t.receive(to).unwrap(),
            vec![0x05, 0x00, 0x02, 0x00, 0x04, 0xAA, 0xBB]
        );
        assert!(matches!(t.receive(to), Err(LinkError::Io(_))));
    }

    #[test]
    fn timeout_keeps_the_pending_read() {
        // A reader that blocks until the test feeds it.
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        struct ChanReader(Receiver<Vec<u8>>, Vec<u8>);
        impl Read for ChanReader {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.1.is_empty() {
                    match self.0.recv() {
                        Ok(v) => self.1 = v,
                        Err(_) => return Ok(0),
                    }
                }
                let n = buf.len().min(self.1.len());
                buf[..n].copy_from_slice(&self.1[..n]);
                self.1.drain(..n);
                Ok(n)
            }
        }
        let mut t = SerialTransport::from_parts(ChanReader(rx, Vec::new()), std::io::sink());
        assert!(matches!(
            t.receive(Duration::from_millis(20)),
            Err(LinkError::Timeout)
        ));
        tx.send(vec![0x01, 0x00]).unwrap();
        tx.send(vec![0x42]).unwrap();
        assert_eq!(
            t.receive(Duration::from_secs(2)).unwrap(),
            vec![0x01, 0x00, 0x42]
        );
    }
}
