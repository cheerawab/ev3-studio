//! USB HID transport (feature `usb`, uses the `hidapi` crate).
//!
//! Framing is in [`super::hid`]. UNTESTED on a real brick.

use std::ffi::CString;
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};
use serde::{Deserialize, Serialize};

use super::hid::{packet_to_reports, ReportAssembler, REPORT_SIZE};
use super::Transport;
use crate::error::{LinkError, Result};

/// LEGO Group USB vendor ID.
pub const VENDOR_ID: u16 = 0x0694;
/// EV3 brick product ID.
pub const PRODUCT_ID: u16 = 0x0005;

/// A brick found on the USB bus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbBrickInfo {
    /// OS device path (pass to [`UsbTransport::open`]).
    pub path: String,
    /// USB serial number string, if reported (the brick's Bluetooth address).
    pub serial: Option<String>,
    /// USB product string, if reported.
    pub product: Option<String>,
}

fn usb_err(e: hidapi::HidError) -> LinkError {
    LinkError::Usb(e.to_string())
}

/// List EV3 bricks connected by USB. Only touches the USB bus when called.
pub fn list_usb_bricks() -> Result<Vec<UsbBrickInfo>> {
    let api = HidApi::new().map_err(usb_err)?;
    let mut out: Vec<UsbBrickInfo> = api
        .device_list()
        .filter(|d| d.vendor_id() == VENDOR_ID && d.product_id() == PRODUCT_ID)
        .map(|d| UsbBrickInfo {
            path: d.path().to_string_lossy().into_owned(),
            serial: d.serial_number().map(str::to_owned),
            product: d.product_string().map(str::to_owned),
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    Ok(out)
}

/// HID packet transport.
pub struct UsbTransport {
    device: HidDevice,
}

impl std::fmt::Debug for UsbTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UsbTransport").finish_non_exhaustive()
    }
}

impl UsbTransport {
    /// Open the brick at `info.path`.
    pub fn open(info: &UsbBrickInfo) -> Result<Self> {
        let api = HidApi::new().map_err(usb_err)?;
        let path = CString::new(info.path.clone())
            .map_err(|_| LinkError::Usb("device path contains NUL".into()))?;
        let device = api.open_path(&path).map_err(usb_err)?;
        Ok(Self { device })
    }

    /// Open the first EV3 brick found.
    pub fn open_first() -> Result<Self> {
        let bricks = list_usb_bricks()?;
        let first = bricks
            .first()
            .ok_or_else(|| LinkError::Usb("no EV3 brick found on USB".into()))?;
        Self::open(first)
    }
}

impl Transport for UsbTransport {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        for report in packet_to_reports(packet) {
            let n = self.device.write(&report).map_err(usb_err)?;
            if n < REPORT_SIZE {
                return Err(LinkError::Usb(format!("short HID write ({n} bytes)")));
            }
        }
        Ok(())
    }

    fn receive(&mut self, timeout: Duration) -> Result<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        let mut assembler = ReportAssembler::new();
        let mut buf = vec![0u8; REPORT_SIZE];
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let ms = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
            let n = self.device.read_timeout(&mut buf, ms).map_err(usb_err)?;
            if n == 0 {
                return Err(LinkError::Timeout);
            }
            if let Some(packet) = assembler.push(&buf[..n]) {
                return Ok(packet);
            }
        }
    }
}
