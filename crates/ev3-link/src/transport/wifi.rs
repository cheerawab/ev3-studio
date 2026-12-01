//! WiFi transport: UDP beacon discovery, TCP connection, text handshake.
//!
//! From the firmware source `lms2012/c_com/c_wifi.c` (and matching public docs):
//! 1. The brick broadcasts a UDP beacon to port 3015 about every 5 s:
//!    `"Serial-Number: %s\r\nPort: %d\r\nName: %s\r\nProtocol: EV3\r\n"` (Port is 5555).
//! 2. The host answers with one UDP byte to the beacon's source address/port.
//! 3. The host opens TCP to `<brick ip>:<Port>` and sends a request containing
//!    `GET /target?sn=<serial>`; the firmware reads up to 100 bytes and only checks for the
//!    substring `"ET /target?sn="`.
//! 4. The brick answers exactly `"Accept:EV340\r\n\r\n"` (16 bytes); after that the TCP
//!    stream carries normal packets.
//!
//! This crate sends `GET /target?sn=<serial> VMTP1.0\r\nProtocol: EV3\r\n\r\n` in a single
//! write. UNTESTED on a real brick (only the pure functions are unit-tested).

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{FrameAssembler, Transport};
use crate::error::{LinkError, Result};

/// UDP port the brick broadcasts its beacon to.
pub const BEACON_PORT: u16 = 3015;
/// TCP port announced by the firmware (`TCP_PORT`).
pub const DEFAULT_TCP_PORT: u16 = 5555;
/// Exact reply of the firmware to an accepted handshake.
pub const HANDSHAKE_ACCEPT: &str = "Accept:EV340\r\n\r\n";
/// The firmware reads at most this many bytes of handshake request.
pub const HANDSHAKE_MAX_LEN: usize = 100;

/// Contents of one beacon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiBeacon {
    /// `Serial-Number:` – the brick's Bluetooth address without colons, e.g. `0016533F0C1E`.
    pub serial: String,
    /// `Port:` – TCP port (5555).
    pub port: u16,
    /// `Name:` – brick name.
    pub name: String,
    /// `Protocol:` – `EV3`.
    pub protocol: String,
}

/// A brick seen during discovery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredBrick {
    /// Beacon contents.
    pub beacon: WifiBeacon,
    /// Address the beacon came from (the brick).
    pub ip: IpAddr,
    /// UDP source port of the beacon (the reply byte goes there).
    pub beacon_source_port: u16,
}

/// Parse a beacon datagram. Lines are `Key: value`, separated by `\r\n` (or `\n`).
pub fn parse_beacon(datagram: &[u8]) -> Result<WifiBeacon> {
    let text = String::from_utf8_lossy(datagram);
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches(['\r', '\0']);
        if let Some((k, v)) = line.split_once(':') {
            fields.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let get = |k: &str| {
        fields
            .get(k)
            .cloned()
            .ok_or_else(|| LinkError::Protocol(format!("beacon has no {k:?} line")))
    };
    let serial = get("serial-number")?;
    if serial.is_empty() {
        return Err(LinkError::Protocol(
            "beacon has an empty serial number".into(),
        ));
    }
    let port = get("port")?
        .parse::<u16>()
        .map_err(|_| LinkError::Protocol("beacon port is not a number".into()))?;
    Ok(WifiBeacon {
        serial,
        port,
        name: get("name").unwrap_or_default(),
        protocol: get("protocol")?,
    })
}

/// Text sent after the TCP connection is open.
pub fn handshake_request(serial: &str) -> String {
    format!("GET /target?sn={serial} VMTP1.0\r\nProtocol: EV3\r\n\r\n")
}

/// Check the brick's handshake answer.
pub fn check_handshake_reply(reply: &[u8]) -> Result<()> {
    if reply.starts_with(b"Accept:EV340") {
        Ok(())
    } else {
        Err(LinkError::Handshake(format!(
            "unexpected answer {:?}",
            String::from_utf8_lossy(reply)
        )))
    }
}

/// Listen for beacons on UDP port 3015 for `listen_for` and return each brick once
/// (latest beacon wins). Fails if the port is in use (e.g. LEGO's software is running).
pub fn discover_wifi_bricks(listen_for: Duration) -> Result<Vec<DiscoveredBrick>> {
    let socket = UdpSocket::bind(("0.0.0.0", BEACON_PORT))?;
    let deadline = Instant::now() + listen_for;
    let mut found: BTreeMap<String, DiscoveredBrick> = BTreeMap::new();
    let mut buf = [0u8; 512];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        socket.set_read_timeout(Some(remaining.max(Duration::from_millis(1))))?;
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => {
                if let Ok(beacon) = parse_beacon(&buf[..n]) {
                    found.insert(
                        beacon.serial.clone(),
                        DiscoveredBrick {
                            beacon,
                            ip: from.ip(),
                            beacon_source_port: from.port(),
                        },
                    );
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                break
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(found.into_values().collect())
}

/// TCP packet transport to a brick that accepted the handshake.
#[derive(Debug)]
pub struct WifiTransport {
    stream: TcpStream,
    assembler: FrameAssembler,
}

impl WifiTransport {
    /// Full sequence: UDP reply byte, TCP connect (retrying until `timeout`), handshake.
    pub fn connect(brick: &DiscoveredBrick, timeout: Duration) -> Result<Self> {
        let deadline = Instant::now() + timeout;
        let udp = UdpSocket::bind(("0.0.0.0", 0))?;
        udp.send_to(&[0x00], SocketAddr::new(brick.ip, brick.beacon_source_port))?;
        let addr = SocketAddr::new(brick.ip, brick.beacon.port);
        let stream = loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(LinkError::Timeout);
            }
            match TcpStream::connect_timeout(&addr, remaining) {
                Ok(s) => break s,
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                    // The brick opens its TCP server shortly after the UDP answer.
                    std::thread::sleep(Duration::from_millis(200).min(remaining));
                }
                Err(e) => return Err(e.into()),
            }
        };
        Self::handshake(stream, &brick.beacon.serial, deadline)
    }

    /// Connect to a known address and do only the TCP handshake (no UDP step).
    pub fn connect_direct(addr: SocketAddr, serial: &str, timeout: Duration) -> Result<Self> {
        let deadline = Instant::now() + timeout;
        let stream = TcpStream::connect_timeout(&addr, timeout)?;
        Self::handshake(stream, serial, deadline)
    }

    fn handshake(mut stream: TcpStream, serial: &str, deadline: Instant) -> Result<Self> {
        stream.set_nodelay(true)?;
        let request = handshake_request(serial);
        if request.len() > HANDSHAKE_MAX_LEN {
            return Err(LinkError::Handshake("serial number too long".into()));
        }
        stream.write_all(request.as_bytes())?;
        let mut reply = Vec::new();
        let mut buf = [0u8; 64];
        // Read exactly the 16-byte accept (never more: packets follow on the same stream).
        while reply.len() < HANDSHAKE_ACCEPT.len() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(LinkError::Timeout);
            }
            stream.set_read_timeout(Some(remaining))?;
            let want = HANDSHAKE_ACCEPT.len() - reply.len();
            let n = stream.read(&mut buf[..want])?;
            if n == 0 {
                return Err(LinkError::Handshake("brick closed the connection".into()));
            }
            reply.extend_from_slice(&buf[..n]);
        }
        check_handshake_reply(&reply)?;
        Ok(Self {
            stream,
            assembler: FrameAssembler::new(),
        })
    }
}

impl Transport for WifiTransport {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        self.stream.write_all(packet)?;
        Ok(())
    }

    fn receive(&mut self, timeout: Duration) -> Result<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 2048];
        loop {
            if let Some(frame) = self.assembler.next_frame() {
                return Ok(frame);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(LinkError::Timeout);
            }
            self.stream.set_read_timeout(Some(remaining))?;
            let n = self.stream.read(&mut buf)?;
            if n == 0 {
                return Err(LinkError::Io(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "brick closed the TCP connection",
                )));
            }
            self.assembler.push(&buf[..n]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_firmware_beacon_format() {
        // Exactly the sprintf format of c_wifi.c.
        let text = format!(
            "Serial-Number: {}\r\nPort: {}\r\nName: {}\r\nProtocol: EV3\r\n",
            "0016533F0C1E", 5555, "EV3"
        );
        let b = parse_beacon(text.as_bytes()).unwrap();
        assert_eq!(
            b,
            WifiBeacon {
                serial: "0016533F0C1E".into(),
                port: 5555,
                name: "EV3".into(),
                protocol: "EV3".into()
            }
        );
    }

    #[test]
    fn beacon_with_spaces_in_name_and_trailing_nul() {
        let b = parse_beacon(
            b"Serial-Number: 001653ABCDEF\r\nPort: 5555\r\nName: My Robot\r\nProtocol: EV3\r\n\0",
        )
        .unwrap();
        assert_eq!(b.name, "My Robot");
        assert!(parse_beacon(b"Port: 5555\r\n").is_err());
        assert!(parse_beacon(b"Serial-Number: X\r\nPort: abc\r\nProtocol: EV3\r\n").is_err());
    }

    #[test]
    fn handshake_text() {
        let r = handshake_request("0016533F0C1E");
        assert_eq!(
            r,
            "GET /target?sn=0016533F0C1E VMTP1.0\r\nProtocol: EV3\r\n\r\n"
        );
        assert!(
            r.contains("ET /target?sn="),
            "firmware looks for this substring"
        );
        assert!(r.len() <= HANDSHAKE_MAX_LEN);
        assert!(check_handshake_reply(HANDSHAKE_ACCEPT.as_bytes()).is_ok());
        assert!(check_handshake_reply(b"HTTP/1.1 404").is_err());
    }
}
