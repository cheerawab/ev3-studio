//! Brick connection held by the app (one at a time), independent of Tauri so it can be
//! unit-tested against `ev3_link`'s mock brick.
//!
//! Brick ids handed to the frontend are self-contained, so `connect` needs no scan cache:
//! - USB: the HID device path;
//! - WiFi: `<ip>|<tcp port>|<beacon source port>|<serial>`;
//! - serial (Bluetooth SPP): the device path (`/dev/cu.EV3-SerialPort`, `\\.\COM5`);
//! - mock: `mock` (only accepted when `EV3_STUDIO_MOCK_BRICK=1`).

use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use ev3_link::direct::{BrickButtons, ListValue, PortsSnapshot, SystemInfo};
use ev3_link::FileEntry;
use ev3_link::mock::{MockBrick, MockTransport};
use ev3_link::{Brick, DiscoveredBrick, LinkError, SerialTransport, Transport, UsbBrickInfo, UsbTransport, WifiBeacon, WifiTransport};
use serde::{Deserialize, Serialize};

use crate::error::CmdError;

/// Environment variable that adds a simulated brick to every scan (`1`, `true`, `yes`, `on`).
pub const MOCK_ENV: &str = "EV3_STUDIO_MOCK_BRICK";
/// Id of the simulated brick.
pub const MOCK_ID: &str = "mock";
/// Name the simulated brick reports.
pub const MOCK_NAME: &str = "EV3 Mock";
/// How long a scan listens for WiFi beacons (the firmware broadcasts one every few seconds while
/// no host is connected).
pub const WIFI_LISTEN: Duration = Duration::from_secs(4);
/// UDP answer + TCP connect + handshake.
pub const WIFI_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Reply timeout for USB / WiFi.
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// Bluetooth SPP answers more slowly.
pub const SERIAL_REPLY_TIMEOUT: Duration = Duration::from_secs(8);

/// How a brick is reached (matches `BrickInfo['kind']` in TypeScript).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Usb,
    Wifi,
    Serial,
}

/// A brick found by a scan (matches `BrickInfo` in TypeScript).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrickInfo {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Result of a scan: what was found, plus non-fatal problems (e.g. the WiFi port is busy).
#[derive(Debug, Clone, Default, Serialize)]
pub struct ScanResult {
    pub bricks: Vec<BrickInfo>,
    pub warnings: Vec<CmdError>,
}

/// Answer of `connect`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConnectInfo {
    pub name: String,
    pub firmware: String,
    /// Battery level 0..=100 %.
    pub battery: u8,
    /// Battery voltage.
    pub voltage: f32,
    pub kind: Kind,
    pub id: String,
}

/// Answer of `ports`: the snapshot plus, when the brick answered that too, buttons and program.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Live {
    #[serde(flatten)]
    pub ports: PortsSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<BrickButtons>,
}

/// Answer of `status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub connected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
}

/// Where to connect to (decoded brick id).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Usb(String),
    Wifi(DiscoveredBrick),
    Serial(String),
    Mock,
}

/// Whether `EV3_STUDIO_MOCK_BRICK` asks for the simulated brick.
pub fn mock_enabled() -> bool {
    mock_flag(std::env::var(MOCK_ENV).ok().as_deref())
}

/// Value of [`MOCK_ENV`] -> enabled?
pub fn mock_flag(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

/// Scan entry of the simulated brick.
pub fn mock_info() -> BrickInfo {
    BrickInfo { kind: Kind::Usb, id: MOCK_ID.into(), name: MOCK_NAME.into(), detail: Some(format!("{MOCK_ENV}=1")) }
}

/// Scan entry of a USB brick (its real name is only known after connecting).
pub fn usb_brick_info(u: &UsbBrickInfo) -> BrickInfo {
    BrickInfo { kind: Kind::Usb, id: u.path.clone(), name: "EV3".into(), detail: u.serial.clone().filter(|s| !s.is_empty()) }
}

/// Scan entry of a WiFi brick.
pub fn wifi_brick_info(d: &DiscoveredBrick) -> BrickInfo {
    let name = if d.beacon.name.trim().is_empty() { "EV3".to_string() } else { d.beacon.name.clone() };
    BrickInfo { kind: Kind::Wifi, id: wifi_id(d), name, detail: Some(d.ip.to_string()) }
}

/// `<ip>|<tcp port>|<beacon source port>|<serial>`
pub fn wifi_id(d: &DiscoveredBrick) -> String {
    format!("{}|{}|{}|{}", d.ip, d.beacon.port, d.beacon_source_port, d.beacon.serial)
}

/// Inverse of [`wifi_id`] (the brick name is not part of the id).
pub fn parse_wifi_id(id: &str) -> Option<DiscoveredBrick> {
    let mut it = id.splitn(4, '|');
    let ip: IpAddr = it.next()?.parse().ok()?;
    let port: u16 = it.next()?.parse().ok()?;
    let src: u16 = it.next()?.parse().ok()?;
    let serial = it.next()?.trim();
    if serial.is_empty() || port == 0 {
        return None;
    }
    Some(DiscoveredBrick {
        beacon: WifiBeacon { serial: serial.into(), port, name: String::new(), protocol: "EV3".into() },
        ip,
        beacon_source_port: src,
    })
}

/// Device path for a serial port the user typed: `COM5` -> `\\.\COM5` on Windows (needed for
/// COM10+), `cu.EV3-SerialPort` -> `/dev/cu.EV3-SerialPort` elsewhere.
pub fn normalize_serial_path(p: &str, windows: bool) -> String {
    let p = p.trim();
    if windows {
        let upper = p.to_ascii_uppercase();
        if upper.starts_with("COM") && upper.len() > 3 && upper[3..].bytes().all(|b| b.is_ascii_digit()) {
            return format!(r"\\.\{upper}");
        }
        p.to_string()
    } else if p.starts_with('/') {
        p.to_string()
    } else {
        format!("/dev/{p}")
    }
}

/// Decode a brick id from the frontend.
pub fn parse_target(kind: Kind, id: &str, allow_mock: bool) -> Result<Target, CmdError> {
    if id == MOCK_ID {
        return if allow_mock { Ok(Target::Mock) } else { Err(CmdError::new("unknown_brick", id)) };
    }
    match kind {
        Kind::Usb if !id.is_empty() => Ok(Target::Usb(id.to_string())),
        Kind::Wifi => parse_wifi_id(id).map(Target::Wifi).ok_or_else(|| CmdError::new("unknown_brick", id)),
        Kind::Serial if !id.trim().is_empty() => Ok(Target::Serial(normalize_serial_path(id, cfg!(windows)))),
        _ => Err(CmdError::new("unknown_brick", id)),
    }
}

/// Bluetooth serial ports among `/dev` entries (macOS `cu.*`, Linux `rfcomm*`). System ports
/// and USB-serial adapters are skipped; names containing "EV3" come first.
pub fn serial_candidates<I: IntoIterator<Item = String>>(dev_entries: I) -> Vec<BrickInfo> {
    const SKIP: [&str; 4] = ["cu.Bluetooth-Incoming-Port", "cu.debug-console", "cu.wlan-debug", "cu.BLTH"];
    const SKIP_PREFIX: [&str; 5] = ["cu.usbmodem", "cu.usbserial", "cu.SLAB", "cu.wchusbserial", "cu.URT"];
    let mut out: Vec<BrickInfo> = dev_entries
        .into_iter()
        .filter(|n| {
            (n.starts_with("cu.") && !SKIP.contains(&n.as_str()) && !SKIP_PREFIX.iter().any(|p| n.starts_with(p))) || n.starts_with("rfcomm")
        })
        .map(|n| {
            let name = n.trim_start_matches("cu.").trim_end_matches("-SerialPort").to_string();
            BrickInfo { kind: Kind::Serial, id: format!("/dev/{n}"), name, detail: Some(format!("/dev/{n}")) }
        })
        .collect();
    out.sort_by_key(|b| (!b.name.to_ascii_uppercase().contains("EV3"), b.name.clone()));
    out
}

/// COM ports from `reg query HKLM\HARDWARE\DEVICEMAP\SERIALCOMM` output, Bluetooth ones first.
/// Lines look like `    \Device\BthModem0    REG_SZ    COM5`.
pub fn parse_serialcomm(reg_output: &str) -> Vec<BrickInfo> {
    let mut out: Vec<(bool, BrickInfo)> = reg_output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let device = parts.next()?;
            let ty = parts.next()?;
            let port = parts.next()?;
            if !ty.starts_with("REG_") || !port.to_ascii_uppercase().starts_with("COM") {
                return None;
            }
            let bt = device.to_ascii_lowercase().contains("bth");
            Some((bt, BrickInfo { kind: Kind::Serial, id: normalize_serial_path(port, true), name: port.to_string(), detail: Some(device.to_string()) }))
        })
        .collect();
    out.sort_by_key(|(bt, b)| (!*bt, b.name.len(), b.name.clone()));
    out.into_iter().map(|(_, b)| b).collect()
}

/// Serial ports of this computer that may be a paired brick.
pub fn list_serial_ports() -> Vec<BrickInfo> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        match std::process::Command::new("reg")
            .args(["query", r"HKLM\HARDWARE\DEVICEMAP\SERIALCOMM"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            Ok(o) => parse_serialcomm(&String::from_utf8_lossy(&o.stdout)),
            Err(_) => Vec::new(),
        }
    }
    #[cfg(not(windows))]
    {
        match std::fs::read_dir("/dev") {
            Ok(rd) => serial_candidates(rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned())),
            Err(_) => Vec::new(),
        }
    }
}

/// Look for bricks: USB and serial ports right away, WiFi beacons for [`WIFI_LISTEN`] (in
/// parallel). Problems with one link type become warnings, the others still report.
pub fn scan(mock: bool) -> ScanResult {
    let wifi = std::thread::spawn(|| ev3_link::discover_wifi_bricks(WIFI_LISTEN));
    let mut out = ScanResult::default();
    if mock {
        out.bricks.push(mock_info());
    }
    match ev3_link::list_usb_bricks() {
        Ok(list) => out.bricks.extend(list.iter().map(usb_brick_info)),
        Err(e) => out.warnings.push(CmdError::new("usb_scan", e.to_string())),
    }
    match wifi.join() {
        Ok(Ok(list)) => out.bricks.extend(list.iter().map(wifi_brick_info)),
        Ok(Err(e)) => {
            let e = CmdError::from(e);
            out.warnings.push(if e.code == "wifi_port_busy" { e } else { CmdError::new("wifi_scan", e.detail) });
        }
        Err(_) => out.warnings.push(CmdError::new("wifi_scan", "discovery thread failed")),
    }
    out.bricks.extend(list_serial_ports());
    out
}

type DynBrick = Brick<Box<dyn Transport + Send>>;

/// Mock transport shared with the state, so tests (and a future debug view) can look inside.
struct SharedMock(Arc<Mutex<MockTransport>>);

impl Transport for SharedMock {
    fn send(&mut self, packet: &[u8]) -> ev3_link::Result<()> {
        lock(&self.0).send(packet)
    }
    fn receive(&mut self, timeout: Duration) -> ev3_link::Result<Vec<u8>> {
        lock(&self.0).receive(timeout)
    }
    fn max_packet_size(&self) -> usize {
        lock(&self.0).max_packet_size()
    }
}

struct Connection {
    brick: DynBrick,
    mock: Option<Arc<Mutex<MockTransport>>>,
}

#[derive(Default)]
struct Inner {
    /// The open link; held for the whole duration of a brick command.
    conn: Mutex<Option<Connection>>,
    /// Name and kind of the connected brick (separate lock: `status` never waits for an upload).
    summary: Mutex<Option<(String, Kind)>>,
}

/// Connection state managed by Tauri (cheap to clone; clones share the connection).
#[derive(Clone, Default)]
pub struct BrickState {
    inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Errors after which the link is unusable (cable pulled, socket closed): forget it.
fn link_lost(e: &LinkError) -> bool {
    matches!(e, LinkError::Io(_) | LinkError::Usb(_))
}

fn open_error(code: &str, e: LinkError) -> CmdError {
    match e {
        LinkError::Handshake(m) => CmdError::new("wifi_handshake", m),
        LinkError::Io(io) if io.kind() == std::io::ErrorKind::PermissionDenied => CmdError::new("permission", io.to_string()),
        other => CmdError::new(code, other.to_string()),
    }
}

impl BrickState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Connected? (never blocks on a running transfer)
    pub fn status(&self) -> Status {
        match &*lock(&self.inner.summary) {
            Some((name, kind)) => Status { connected: true, name: Some(name.clone()), kind: Some(*kind) },
            None => Status { connected: false, name: None, kind: None },
        }
    }

    /// Open a link (closing the previous one) and read name, firmware version and battery.
    pub fn connect(&self, target: Target) -> Result<ConnectInfo, CmdError> {
        let mut conn = lock(&self.inner.conn);
        *conn = None;
        *lock(&self.inner.summary) = None;
        let (transport, mock, kind, id, timeout): (Box<dyn Transport + Send>, _, _, _, _) = match target {
            Target::Usb(path) => {
                let info = UsbBrickInfo { path: path.clone(), serial: None, product: None };
                let t = UsbTransport::open(&info).map_err(|e| open_error("usb_open", e))?;
                (Box::new(t), None, Kind::Usb, path, REPLY_TIMEOUT)
            }
            Target::Wifi(d) => {
                let id = wifi_id(&d);
                let t = WifiTransport::connect(&d, WIFI_CONNECT_TIMEOUT).map_err(|e| open_error("wifi_connect", e))?;
                (Box::new(t), None, Kind::Wifi, id, REPLY_TIMEOUT)
            }
            Target::Serial(path) => {
                let t = SerialTransport::open(&path).map_err(|e| open_error("serial_open", e))?;
                (Box::new(t), None, Kind::Serial, path, SERIAL_REPLY_TIMEOUT)
            }
            Target::Mock => {
                let mut b = MockBrick::new();
                // something to look at in the port view
                b.set_motor(1, 7, 0, 90);
                b.set_motor(2, 7, 35, -1240);
                b.set_sensor(1, 16, 0, 1.0);
                b.set_sensor(3, 29, 2, 5.0);
                b.set_sensor(4, 30, 0, 23.4);
                b.set_button(1, true);
                b.set_program_array(3, &[1.0, 2.5]);
                b.set_brick_name(MOCK_NAME);
                let shared = Arc::new(Mutex::new(MockTransport::new(b)));
                (Box::new(SharedMock(shared.clone())), Some(shared), Kind::Usb, MOCK_ID.to_string(), REPLY_TIMEOUT)
            }
        };
        let mut brick: DynBrick = Brick::new(transport);
        brick.set_timeout(timeout);
        let query = |b: &mut DynBrick| -> ev3_link::Result<(String, String, ev3_link::Battery)> {
            Ok((b.brick_name()?, b.firmware_version()?, b.battery()?))
        };
        let (name, firmware, battery) = query(&mut brick).map_err(|e| match e {
            LinkError::Timeout => CmdError::new("no_answer", e.to_string()),
            other => CmdError::from(other),
        })?;
        let name = if name.trim().is_empty() { "EV3".to_string() } else { name.trim().to_string() };
        *conn = Some(Connection { brick, mock });
        *lock(&self.inner.summary) = Some((name.clone(), kind));
        Ok(ConnectInfo { name, firmware, battery: battery.level_percent, voltage: battery.voltage, kind, id })
    }

    /// Close the link (no error when nothing is connected).
    pub fn disconnect(&self) {
        *lock(&self.inner.conn) = None;
        *lock(&self.inner.summary) = None;
    }

    fn with_brick<R>(&self, f: impl FnOnce(&mut DynBrick) -> ev3_link::Result<R>) -> Result<R, CmdError> {
        let mut conn = lock(&self.inner.conn);
        let Some(c) = conn.as_mut() else {
            return Err(CmdError::new("not_connected", ""));
        };
        match f(&mut c.brick) {
            Ok(r) => Ok(r),
            Err(e) => {
                if link_lost(&e) {
                    *conn = None;
                    *lock(&self.inner.summary) = None;
                    return Err(CmdError::new("link_lost", e.to_string()));
                }
                Err(e.into())
            }
        }
    }

    /// Upload to `../prjs/<project>/<program>.rbf`; with `run`, stop the running program first
    /// and start the new one afterwards. Returns the brick path.
    pub fn download_and_run(&self, project: &str, program: &str, rbf: &[u8], run: bool) -> Result<String, CmdError> {
        // Name problems are reported before the brick is touched (and even when not connected).
        ev3_link::names::program_path(project, program)?;
        self.with_brick(|b| {
            if run {
                b.stop_program()?;
            }
            let path = b.upload_program(project, program, rbf)?;
            if run {
                b.run_program(&path)?;
            }
            Ok(path)
        })
    }

    /// For reads that are repeated (the live views): never waits for a running transfer,
    /// answers `busy` instead.
    fn peek<R>(&self, f: impl FnOnce(&mut DynBrick) -> ev3_link::Result<R>) -> Result<R, CmdError> {
        let Ok(mut conn) = self.inner.conn.try_lock() else {
            return Err(CmdError::new("busy", ""));
        };
        let Some(c) = conn.as_mut() else {
            return Err(CmdError::new("not_connected", ""));
        };
        match f(&mut c.brick) {
            Ok(r) => Ok(r),
            Err(e) => {
                if link_lost(&e) {
                    *conn = None;
                    *lock(&self.inner.summary) = None;
                    return Err(CmdError::new("link_lost", e.to_string()));
                }
                Err(e.into())
            }
        }
    }

    /// What is on the eight ports right now, the buttons and whether a program runs. The
    /// buttons are a second command: when the brick refuses it, the ports still arrive.
    pub fn ports(&self) -> Result<Live, CmdError> {
        self.peek(|b| {
            let ports = b.ports()?;
            let state = match b.buttons() {
                Ok(s) => Some(s),
                Err(LinkError::DirectFailed) | Err(LinkError::Protocol(_)) => None,
                Err(e) => return Err(e),
            };
            Ok(Live { ports, state })
        })
    }

    pub fn info(&self) -> Result<SystemInfo, CmdError> {
        self.peek(|b| b.system_info())
    }

    /// Bytes of the running program's global variables; `None` when no program runs.
    pub fn globals(&self, offset: u32, size: u32) -> Result<Option<Vec<u8>>, CmdError> {
        self.peek(|b| b.read_globals(offset, size.min(8192)))
    }

    /// Length and first items of the running program's lists (by their handles).
    pub fn lists(&self, handles: &[u16]) -> Result<Vec<Option<ListValue>>, CmdError> {
        self.peek(|b| b.read_lists(&handles[..handles.len().min(256)]))
    }

    /// The LCD (178 x 128 bytes, 1 = dark), or `None` when the brick does not give it out.
    pub fn screen(&self) -> Result<Option<Vec<u8>>, CmdError> {
        self.peek(|b| b.screen())
    }

    /// Switch a sensor (port 1..=4) to another mode; returns the value there.
    pub fn sensor_mode(&self, port: u8, mode: u8) -> Result<f32, CmdError> {
        if !(1..=4).contains(&port) || mode > 7 {
            return Err(CmdError::new("internal", "port or mode out of range"));
        }
        self.with_brick(|b| b.set_sensor_mode(port - 1, mode))
    }

    /// Files and folders of a brick folder (`../prjs/` ...).
    pub fn files(&self, path: &str) -> Result<Vec<FileEntry>, CmdError> {
        self.with_brick(|b| b.list_files(path))
    }

    pub fn file_read(&self, path: &str) -> Result<Vec<u8>, CmdError> {
        self.with_brick(|b| b.read_file(path))
    }

    pub fn file_delete(&self, path: &str) -> Result<(), CmdError> {
        self.with_brick(|b| b.delete_file(path))
    }

    /// Start a program that is already on the brick (stops the running one first).
    pub fn run_path(&self, path: &str) -> Result<(), CmdError> {
        self.with_brick(|b| {
            b.stop_program()?;
            b.run_program(path)
        })
    }

    /// Stop the program running on the brick.
    pub fn stop(&self) -> Result<(), CmdError> {
        self.with_brick(|b| b.stop_program())
    }

    /// Look at the simulated brick (only when connected to it).
    pub fn with_mock<R>(&self, f: impl FnOnce(&MockBrick) -> R) -> Option<R> {
        let conn = lock(&self.inner.conn);
        let m = conn.as_ref()?.mock.as_ref()?;
        let t = lock(m);
        Some(f(t.brick()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RBF: &[u8] = b"LEGO\x20\x00\x00\x00\x68\x00\x01\x00\x00\x00\x00\x00 test program bytes";

    #[test]
    fn wifi_ids_round_trip() {
        let d = DiscoveredBrick {
            beacon: WifiBeacon { serial: "0016533F0C1E".into(), port: 5555, name: "Robot".into(), protocol: "EV3".into() },
            ip: "192.168.1.23".parse().unwrap(),
            beacon_source_port: 49152,
        };
        let info = wifi_brick_info(&d);
        assert_eq!((info.kind, info.name.as_str(), info.detail.as_deref()), (Kind::Wifi, "Robot", Some("192.168.1.23")));
        assert_eq!(info.id, "192.168.1.23|5555|49152|0016533F0C1E");
        let back = parse_wifi_id(&info.id).unwrap();
        assert_eq!((back.ip, back.beacon.port, back.beacon_source_port, back.beacon.serial.as_str()), (d.ip, 5555, 49152, "0016533F0C1E"));
        assert!(parse_wifi_id("fe80::1|5555|3015|ABC").is_some(), "IPv6 works (no '|' in addresses)");
        for bad in ["", "1.2.3.4", "1.2.3.4|x|1|S", "1.2.3.4|5555|1|", "nope|5555|1|S", "1.2.3.4|0|1|S"] {
            assert!(parse_wifi_id(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn targets() {
        assert_eq!(parse_target(Kind::Usb, MOCK_ID, true).unwrap(), Target::Mock);
        assert_eq!(parse_target(Kind::Usb, MOCK_ID, false).unwrap_err().code, "unknown_brick");
        assert_eq!(parse_target(Kind::Usb, "DevSrvsID:4294971234", false).unwrap(), Target::Usb("DevSrvsID:4294971234".into()));
        assert!(matches!(parse_target(Kind::Wifi, "10.0.0.5|5555|3015|001653AABBCC", false).unwrap(), Target::Wifi(_)));
        assert_eq!(parse_target(Kind::Wifi, "garbage", false).unwrap_err().code, "unknown_brick");
        assert_eq!(parse_target(Kind::Serial, "  ", false).unwrap_err().code, "unknown_brick");
        assert_eq!(parse_target(Kind::Usb, "", false).unwrap_err().code, "unknown_brick");
    }

    #[test]
    fn serial_paths() {
        assert_eq!(normalize_serial_path("com12", true), r"\\.\COM12");
        assert_eq!(normalize_serial_path(r"\\.\COM3", true), r"\\.\COM3");
        assert_eq!(normalize_serial_path("COMX", true), "COMX");
        assert_eq!(normalize_serial_path("cu.EV3-SerialPort", false), "/dev/cu.EV3-SerialPort");
        assert_eq!(normalize_serial_path("/dev/rfcomm0", false), "/dev/rfcomm0");
    }

    #[test]
    fn serial_candidates_skip_system_ports() {
        let dev = ["cu.Bluetooth-Incoming-Port", "tty.EV3-SerialPort", "cu.usbmodem1101", "cu.Robot7-SerialPort", "cu.EV3-SerialPort", "null", "cu.debug-console", "rfcomm0"];
        let found = serial_candidates(dev.iter().map(|s| s.to_string()));
        let ids: Vec<_> = found.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["/dev/cu.EV3-SerialPort", "/dev/cu.Robot7-SerialPort", "/dev/rfcomm0"]);
        assert_eq!(found[0].name, "EV3");
        assert_eq!(found[1].name, "Robot7");
        assert!(found.iter().all(|b| b.kind == Kind::Serial));
    }

    #[test]
    fn windows_serialcomm_parsing() {
        let out = "\r\nHKEY_LOCAL_MACHINE\\HARDWARE\\DEVICEMAP\\SERIALCOMM\r\n    \\Device\\Serial0    REG_SZ    COM1\r\n    \\Device\\BthModem1    REG_SZ    COM12\r\n    \\Device\\BthModem0    REG_SZ    COM5\r\n\r\n";
        let found = parse_serialcomm(out);
        let names: Vec<_> = found.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["COM5", "COM12", "COM1"]);
        assert_eq!(found[0].id, r"\\.\COM5");
        assert_eq!(found[0].detail.as_deref(), Some(r"\Device\BthModem0"));
        assert!(parse_serialcomm("ERROR: The system was unable to find the specified registry key").is_empty());
    }

    #[test]
    fn mock_brick_connect_download_run_stop() {
        let st = BrickState::new();
        assert_eq!(st.status(), Status { connected: false, name: None, kind: None });
        assert_eq!(st.download_and_run("Demo", "hello", RBF, true).unwrap_err().code, "not_connected");
        assert_eq!(st.stop().unwrap_err().code, "not_connected");

        let info = st.connect(parse_target(Kind::Usb, MOCK_ID, true).unwrap()).unwrap();
        assert_eq!((info.name.as_str(), info.firmware.as_str(), info.battery, info.kind), (MOCK_NAME, "V1.10E", 80, Kind::Usb));
        assert!((info.voltage - 7.8).abs() < 0.01);
        assert_eq!(st.status(), Status { connected: true, name: Some(MOCK_NAME.into()), kind: Some(Kind::Usb) });

        let path = st.download_and_run("Demo", "hello", RBF, true).unwrap();
        assert_eq!(path, "../prjs/Demo/hello.rbf");
        assert_eq!(st.with_mock(|b| b.file(&path).map(<[u8]>::to_vec)).flatten().as_deref(), Some(RBF));
        // the brick reports the running program with its absolute path
        let running = st.with_mock(|b| b.running_program().map(str::to_owned)).flatten().unwrap();
        assert!(running.ends_with("prjs/Demo/hello.rbf"), "{running}");

        // a second download-and-run replaces the running program (stop first, then run again)
        let rbf2 = [RBF, b" v2"].concat();
        st.download_and_run("Demo", "hello", &rbf2, true).unwrap();
        assert_eq!(st.with_mock(|b| b.started_programs().len()), Some(2));
        assert_eq!(st.with_mock(|b| b.file(&path).map(<[u8]>::len)).flatten(), Some(rbf2.len()));

        st.stop().unwrap();
        assert_eq!(st.with_mock(|b| b.running_program().is_none()), Some(true));

        // download only
        assert_eq!(st.download_and_run("Demo", "other", RBF, false).unwrap(), "../prjs/Demo/other.rbf");
        assert_eq!(st.with_mock(|b| (b.running_program().is_none(), b.started_programs().len())), Some((true, 2)));
        assert_eq!(st.with_mock(|b| b.violations().to_vec()), Some(vec![]));

        st.disconnect();
        assert!(!st.status().connected);
        assert!(st.with_mock(|_| ()).is_none());
    }

    #[test]
    fn download_errors_are_friendly() {
        let st = BrickState::new();
        // name checks happen before the brick is touched, even when not connected
        let e = st.download_and_run("釣魚", "fish", RBF, true).unwrap_err();
        assert_eq!((e.code.as_str(), e.detail.as_str()), ("name_char", "釣"));
        assert_eq!(st.download_and_run("Demo", "SD_Card", RBF, true).map_err(|e| e.code).unwrap_err(), "not_connected");
        assert_eq!(st.download_and_run("SD_Card", "x", RBF, true).unwrap_err().code, "name_reserved");
        st.connect(Target::Mock).unwrap();
        assert_eq!(st.download_and_run("Demo", "x", b"not an rbf", true).unwrap_err().code, "protocol");
        assert!(st.status().connected, "a rejected file keeps the connection");
    }

    #[test]
    fn mock_env_flag() {
        for on in ["1", "true", "YES", " on "] {
            assert!(mock_flag(Some(on)), "{on}");
        }
        for off in [None, Some(""), Some("0"), Some("false"), Some("mock")] {
            assert!(!mock_flag(off), "{off:?}");
        }
    }

    #[test]
    fn json_shapes_match_typescript() {
        let v = serde_json::to_value(mock_info()).unwrap();
        assert_eq!(v, serde_json::json!({ "kind": "usb", "id": "mock", "name": MOCK_NAME, "detail": "EV3_STUDIO_MOCK_BRICK=1" }));
        let v = serde_json::to_value(Status { connected: false, name: None, kind: None }).unwrap();
        assert_eq!(v, serde_json::json!({ "connected": false }));
        let st = BrickState::new();
        assert_eq!(st.ports().unwrap_err().code, "not_connected");
        st.connect(Target::Mock).unwrap();
        let v = serde_json::to_value(st.ports().unwrap()).unwrap();
        assert_eq!(v["sensors"][0], serde_json::json!({ "type": 16, "mode": 0, "value": 1.0 }));
        assert_eq!(v["sensors"][1], serde_json::json!({ "type": 126, "mode": 0, "value": 0.0 }));
        assert_eq!(v["motors"][2], serde_json::json!({ "type": 7, "speed": 35, "degrees": -1240 }));
        assert_eq!(v["motors"][0]["type"], 126);
        assert_eq!(v["battery"]["level_percent"], 80);
        assert_eq!(v["state"], serde_json::json!({ "buttons": [false, true, false, false, false, false], "program": 0x40, "running": false }));
        let i = serde_json::to_value(st.info().unwrap()).unwrap();
        assert_eq!((i["hardware"].as_str(), i["volume"].as_u64(), i["sd_present"].as_bool()), (Some("V0.60"), Some(80), Some(false)));
        assert!(i["memory_free_kb"].as_i64().unwrap() > 1000);
        // the screen: nothing to read on the mock until a frame buffer file is there
        assert_eq!(st.screen().unwrap(), None);
        // a sensor's mode changes only when asked to
        assert_eq!(st.with_mock(|m| m.sensor_mode(3)).unwrap(), Some(2));
        assert_eq!(st.sensor_mode(3, 0).unwrap(), 5.0);
        assert_eq!(st.with_mock(|m| m.sensor_mode(3)).unwrap(), Some(0));
        assert_eq!(st.sensor_mode(9, 0).unwrap_err().code, "internal");
        // files: download one, list it, read it back, run it, read its variables, delete it
        let path = st.download_and_run("Demo", "Demo", RBF, false).unwrap();
        let list = st.files("../prjs/Demo").unwrap();
        assert!(list.iter().any(|f| f.name == "Demo.rbf" && f.size as usize == RBF.len()), "{list:?}");
        assert_eq!(st.file_read(&path).unwrap(), RBF);
        assert_eq!(st.globals(0, 8).unwrap(), None, "nothing runs: no variables (not stale bytes)");
        st.run_path(&path).unwrap();
        assert!(st.ports().unwrap().state.unwrap().running);
        assert_eq!(st.globals(2, 600).unwrap().map(|g| g.len()), Some(600));
        let l = serde_json::to_value(st.lists(&[3, 9]).unwrap()).unwrap();
        assert_eq!(l, serde_json::json!([null, null]), "one handle of the group is no list: the brick refuses the group");
        let l = serde_json::to_value(st.lists(&[3]).unwrap()).unwrap();
        assert_eq!(l, serde_json::json!([{ "length": 2, "items": [1.0, 2.5] }]));
        st.file_delete(&path).unwrap();
        assert!(!st.files("../prjs/Demo").unwrap().iter().any(|f| f.name == "Demo.rbf"));
        assert_eq!(st.with_mock(|m| m.violations().to_vec()).unwrap(), Vec::<String>::new());
        let k: Kind = serde_json::from_str("\"serial\"").unwrap();
        assert_eq!(k, Kind::Serial);
    }
}
