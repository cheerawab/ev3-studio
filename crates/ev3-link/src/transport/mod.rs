//! Transports move complete framed packets between host and brick.
//!
//! The EV3 protocol is identical on USB, Bluetooth and WiFi (dev kit chapter 2); only the
//! way bytes travel differs:
//! - [`usb`] (feature `usb`): HID reports of 1024 bytes ([`hid`] has the pure framing code);
//! - [`wifi`]: UDP beacon discovery + TCP stream after a text handshake;
//! - [`serial`]: Bluetooth SPP virtual serial port (or any blocking byte stream);
//! - [`replay`]: for callers that cannot block (the web version);
//! - [`crate::mock::MockTransport`]: in-process mock brick for tests.
//!
//! Discovery helpers only touch the network / USB bus when explicitly called.

use std::io::Read;
use std::time::Duration;

use crate::error::Result;
use crate::protocol::MAX_PACKET_SIZE;

pub mod hid;
pub mod replay;
pub mod serial;
#[cfg(feature = "usb")]
pub mod usb;
pub mod wifi;

/// A link to one brick. Implementations must deliver whole packets (size prefix included).
pub trait Transport {
    /// Send one complete packet (including its 2-byte size prefix).
    fn send(&mut self, packet: &[u8]) -> Result<()>;

    /// Receive one complete packet (including its size prefix), waiting at most `timeout`.
    /// Returns [`LinkError::Timeout`](crate::LinkError::Timeout) if nothing arrived.
    fn receive(&mut self, timeout: Duration) -> Result<Vec<u8>>;

    /// Largest packet this transport should be given; used for download chunking.
    fn max_packet_size(&self) -> usize {
        MAX_PACKET_SIZE
    }
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        (**self).send(packet)
    }
    fn receive(&mut self, timeout: Duration) -> Result<Vec<u8>> {
        (**self).receive(timeout)
    }
    fn max_packet_size(&self) -> usize {
        (**self).max_packet_size()
    }
}

impl<T: Transport + ?Sized> Transport for &mut T {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        (**self).send(packet)
    }
    fn receive(&mut self, timeout: Duration) -> Result<Vec<u8>> {
        (**self).receive(timeout)
    }
    fn max_packet_size(&self) -> usize {
        (**self).max_packet_size()
    }
}

/// Read exactly one packet from a blocking reader (2 size bytes, then that many bytes).
pub fn read_frame<R: Read + ?Sized>(reader: &mut R) -> std::io::Result<Vec<u8>> {
    let mut size = [0u8; 2];
    reader.read_exact(&mut size)?;
    let len = u16::from_le_bytes(size) as usize;
    let mut packet = vec![0u8; len + 2];
    packet[..2].copy_from_slice(&size);
    reader.read_exact(&mut packet[2..])?;
    Ok(packet)
}

/// Collects stream bytes and cuts them into packets using the size prefix.
#[derive(Debug, Default, Clone)]
pub struct FrameAssembler {
    buf: Vec<u8>,
}

impl FrameAssembler {
    /// Empty assembler.
    pub fn new() -> Self {
        Self::default()
    }

    /// Append received bytes.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Take the next complete packet, if one is buffered.
    pub fn next_frame(&mut self) -> Option<Vec<u8>> {
        if self.buf.len() < 2 {
            return None;
        }
        let total = u16::from_le_bytes([self.buf[0], self.buf[1]]) as usize + 2;
        if self.buf.len() < total {
            return None;
        }
        let rest = self.buf.split_off(total);
        Some(std::mem::replace(&mut self.buf, rest))
    }

    /// Bytes buffered but not yet part of a complete packet.
    pub fn pending(&self) -> usize {
        self.buf.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembler_splits_and_joins() {
        let mut a = FrameAssembler::new();
        a.push(&[0x03, 0x00, 1]);
        assert_eq!(a.next_frame(), None);
        a.push(&[2, 3, 0x02, 0x00, 9]);
        assert_eq!(a.next_frame(), Some(vec![0x03, 0x00, 1, 2, 3]));
        assert_eq!(a.next_frame(), None);
        a.push(&[8]);
        assert_eq!(a.next_frame(), Some(vec![0x02, 0x00, 9, 8]));
        assert_eq!(a.pending(), 0);
    }

    #[test]
    fn read_frame_reads_exactly_one() {
        let data = [0x01u8, 0x00, 7, 0x01, 0x00, 8];
        let mut cur = std::io::Cursor::new(&data[..]);
        assert_eq!(read_frame(&mut cur).unwrap(), vec![1, 0, 7]);
        assert_eq!(read_frame(&mut cur).unwrap(), vec![1, 0, 8]);
        assert!(read_frame(&mut cur).is_err());
    }
}
