//! Ready-made direct commands for brick control and parsers for their replies.
//!
//! Each builder returns a [`DirectCommand`]; send it with
//! [`Brick::direct`](crate::Brick::direct) (or encode it yourself) and decode the reply's
//! global bytes with the matching `parse_*` function.

use serde::{Deserialize, Serialize};

use crate::bytecode::{op, sub, Bytecode, USER_SLOT};
use crate::error::{LinkError, Result};
use crate::names::MAX_BRICK_FILENAME;
use crate::protocol::DirectCommand;

/// Global bytes reserved for the firmware version string (`FWVERS_SIZE` is 7, e.g. "V1.10E").
pub const FW_VERSION_BYTES: u8 = 16;
/// Global bytes reserved for the brick name (on-brick UI limits names to 12 characters).
pub const BRICK_NAME_BYTES: u8 = 32;

/// Battery state.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Battery {
    /// Battery voltage in volts (`GET_VBATT`).
    pub voltage: f32,
    /// Charge level 0..=100 % as computed by the firmware (`GET_LBATT`).
    pub level_percent: u8,
}

/// Device type numbers of lms2012.h (`TYPE_*`) and the sensor type list that matter to a port view.
pub mod device {
    /// EV3 large motor
    pub const LARGE_MOTOR: u8 = 7;
    /// EV3 medium motor
    pub const MEDIUM_MOTOR: u8 = 8;
    /// EV3 touch sensor
    pub const TOUCH: u8 = 16;
    /// EV3 colour sensor
    pub const COLOR: u8 = 29;
    /// EV3 ultrasonic sensor
    pub const ULTRASONIC: u8 = 30;
    /// EV3 gyro sensor
    pub const GYRO: u8 = 32;
    /// EV3 infrared sensor
    pub const INFRARED: u8 = 33;
    /// something is plugged in, the brick is still finding out what
    pub const UNKNOWN: u8 = 125;
    /// nothing plugged in
    pub const NONE: u8 = 126;
    /// plugged in, but the brick cannot use it
    pub const ERROR: u8 = 127;
}

/// What the brick has on one sensor port right now.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SensorReading {
    /// Device type (`device::*`; 126 = nothing).
    #[serde(rename = "type")]
    pub device_type: u8,
    /// The mode the sensor is in (set by the running program or the brick; a reading never changes it).
    pub mode: u8,
    /// Value in that mode, in the sensor's own unit (cm, %, degrees, colour number, 0/1).
    pub value: f32,
}

/// What the brick has on one motor port right now.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MotorReading {
    /// Device type (7 large, 8 medium, 126 = nothing).
    #[serde(rename = "type")]
    pub device_type: u8,
    /// Speed -100..100 as the firmware measures it.
    pub speed: i8,
    /// Rotation in degrees as a program reads it (reset by "reset rotation").
    pub degrees: i32,
}

/// All eight ports and the battery, read with one command.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PortsSnapshot {
    /// Sensor ports 1..4.
    pub sensors: [SensorReading; 4],
    /// Motor ports A..D.
    pub motors: [MotorReading; 4],
    /// Battery state.
    pub battery: Battery,
}

/// Global bytes of a [`ports`] reply: 8 per sensor, 8 per motor, 4 scratch, 5 battery.
pub const PORTS_BYTES: u16 = 76;

/// Read what is plugged into all ports and its current values, without changing anything.
///
/// Per sensor port `n` (0..3): `opINPUT_DEVICE GET_TYPEMODE 0 n -> type, mode` and
/// `opINPUT_READSI 0 n 0 -1 -> value`. Type 0 (`TYPE_KEEP`) and mode -1 (`MODE_KEEP`) leave the
/// sensor as the running program set it (c_input.c `cInputSetType`); READSI never waits, unlike
/// READY_SI. Per motor port `n`: `GET_TYPEMODE 0 16+n` (outputs are input devices 16..19,
/// `cInputCompressDevice`), `opOUTPUT_READ 0 n -> speed, tacho` and `opOUTPUT_GET_COUNT 0 n ->
/// count` (the count a program reads; OUTPUT_READ's tacho is the step counter, not used).
/// Then the battery as in [`battery`].
pub fn ports() -> DirectCommand {
    let mut b = Bytecode::new();
    for n in 0..4u16 {
        let at = 8 * n;
        b.op(op::INPUT_DEVICE).lc0(sub::GET_TYPEMODE as i8).lc0(0).lc0(n as i8).gv(at).gv(at + 1);
        b.op(op::INPUT_READSI).lc0(0).lc0(n as i8).lc0(0).lc0(-1).gv(at + 4);
    }
    for n in 0..4u16 {
        let at = 32 + 8 * n;
        b.op(op::INPUT_DEVICE).lc0(sub::GET_TYPEMODE as i8).lc0(0).lc0(16 + n as i8).gv(at).gv(at + 1);
        b.op(op::OUTPUT_READ).lc0(0).lc0(n as i8).gv(at + 2).gv(64);
        b.op(op::OUTPUT_GET_COUNT).lc0(0).lc0(n as i8).gv(at + 4);
    }
    b.op(op::UI_READ).lc0(sub::GET_VBATT as i8).gv(68);
    b.op(op::UI_READ).lc0(sub::GET_LBATT as i8).gv(72);
    DirectCommand::new(PORTS_BYTES, 0, b.into_bytes())
}

/// Parse the globals of a [`ports`] reply.
pub fn parse_ports(globals: &[u8]) -> Result<PortsSnapshot> {
    if globals.len() < PORTS_BYTES as usize - 3 {
        return Err(LinkError::Protocol(format!("ports reply too short ({} bytes)", globals.len())));
    }
    let f = |at: usize| f32::from_le_bytes([globals[at], globals[at + 1], globals[at + 2], globals[at + 3]]);
    let i = |at: usize| i32::from_le_bytes([globals[at], globals[at + 1], globals[at + 2], globals[at + 3]]);
    let sensor = |n: usize| {
        let v = f(8 * n + 4);
        SensorReading { device_type: globals[8 * n], mode: globals[8 * n + 1], value: if v.is_finite() { v } else { 0.0 } }
    };
    let motor = |n: usize| MotorReading { device_type: globals[32 + 8 * n], speed: globals[34 + 8 * n] as i8, degrees: i(36 + 8 * n) };
    Ok(PortsSnapshot {
        sensors: [sensor(0), sensor(1), sensor(2), sensor(3)],
        motors: [motor(0), motor(1), motor(2), motor(3)],
        battery: Battery { voltage: f(68), level_percent: globals[72] },
    })
}

/// Load `path` into the user slot and start it.
///
/// This is the exact sequence of dev kit §4.2.1 ("Start program Demo"):
/// `opFILE LC0(LOAD_IMAGE) LC2(USER_SLOT) LCS path GV0(0) GV0(4)`,
/// `opPROGRAM_START LC0(USER_SLOT) GV0(0) GV0(4) LC0(0)` with 8 global bytes
/// (image size at offset 0, image address at offset 4).
///
/// `path` is relative to `/home/root/lms2012/sys`, e.g. `../prjs/MyProject/Prog.rbf`.
pub fn run_program(path: &str) -> Result<DirectCommand> {
    if path.is_empty() || path.len() >= MAX_BRICK_FILENAME || !path.is_ascii() {
        return Err(LinkError::Protocol(format!(
            "program path must be 1..{MAX_BRICK_FILENAME} ASCII bytes: {path:?}"
        )));
    }
    let mut b = Bytecode::new();
    b.op(op::FILE)
        .lc0(sub::LOAD_IMAGE as i8)
        .lc2(USER_SLOT as i16);
    b.lcs(path)?;
    b.gv0(0).gv0(4);
    b.op(op::PROGRAM_START)
        .lc0(USER_SLOT as i8)
        .gv0(0)
        .gv0(4)
        .lc0(0);
    Ok(DirectCommand::new(8, 0, b.into_bytes()))
}

/// [`run_program`] preceded by `opMOVE32_32 LC0(0) GV0(0)` and `opMOVE32_32 LC0(0) GV0(4)`.
///
/// Why: LOAD_IMAGE never fails the direct command (c_memory.c ends the case with
/// `DspStat = NOBREAK`). A missing file yields image size 0; if the user slot is busy it
/// does not write the globals at all, and the reply globals buffer (`ComInstance.Globals`)
/// is not cleared between commands. Zeroing first makes "size 0" a reliable failure signal;
/// check it with [`parse_run_result`].
pub fn run_program_checked(path: &str) -> Result<DirectCommand> {
    let tail = run_program(path)?;
    let mut b = Bytecode::new();
    b.op(op::MOVE32_32).lc0(0).gv0(0);
    b.op(op::MOVE32_32).lc0(0).gv0(4);
    b.raw(&tail.code);
    Ok(DirectCommand::new(8, 0, b.into_bytes()))
}

/// Image size loaded by a [`run_program_checked`] reply (0 = not loaded / not started).
pub fn parse_run_result(globals: &[u8]) -> Result<u32> {
    if globals.len() < 8 {
        return Err(LinkError::Protocol(format!(
            "run reply too short ({} bytes)",
            globals.len()
        )));
    }
    Ok(u32::from_le_bytes([
        globals[0], globals[1], globals[2], globals[3],
    ]))
}

/// Stop the program in the user slot: `opPROGRAM_STOP LC0(USER_SLOT)` (c_com.h example).
pub fn stop_program() -> DirectCommand {
    let mut b = Bytecode::new();
    b.op(op::PROGRAM_STOP).lc0(USER_SLOT as i8);
    DirectCommand::new(0, 0, b.into_bytes())
}

/// Read battery voltage (float at global 0) and level (byte at global 4).
pub fn battery() -> DirectCommand {
    let mut b = Bytecode::new();
    b.op(op::UI_READ).lc0(sub::GET_VBATT as i8).gv0(0);
    b.op(op::UI_READ).lc0(sub::GET_LBATT as i8).gv0(4);
    DirectCommand::new(5, 0, b.into_bytes())
}

/// Parse the globals of a [`battery`] reply.
pub fn parse_battery(globals: &[u8]) -> Result<Battery> {
    if globals.len() < 5 {
        return Err(LinkError::Protocol(format!(
            "battery reply too short ({} bytes)",
            globals.len()
        )));
    }
    Ok(Battery {
        voltage: f32::from_le_bytes([globals[0], globals[1], globals[2], globals[3]]),
        level_percent: globals[4],
    })
}

/// Read the firmware version string, e.g. `V1.10E`:
/// `opUI_READ LC0(GET_FW_VERS) LC0(16) GV0(0)`.
pub fn firmware_version() -> DirectCommand {
    let mut b = Bytecode::new();
    b.op(op::UI_READ)
        .lc0(sub::GET_FW_VERS as i8)
        .lc(FW_VERSION_BYTES as i32)
        .gv0(0);
    DirectCommand::new(FW_VERSION_BYTES as u16, 0, b.into_bytes())
}

/// Read the brick name: `opCOM_GET LC0(GET_BRICKNAME) LC1(32) GV0(0)`.
pub fn brick_name() -> DirectCommand {
    let mut b = Bytecode::new();
    b.op(op::COM_GET)
        .lc0(sub::GET_BRICKNAME as i8)
        .lc(BRICK_NAME_BYTES as i32)
        .gv0(0);
    DirectCommand::new(BRICK_NAME_BYTES as u16, 0, b.into_bytes())
}

/// Play a tone: `opSOUND LC0(TONE) LC1(volume) LC2(freq) LC2(ms)` (dev kit §4.2.5).
/// Handy to identify which brick is connected.
pub fn play_tone(volume: u8, frequency_hz: u16, duration_ms: u16) -> DirectCommand {
    let mut b = Bytecode::new();
    b.op(op::SOUND)
        .lc0(sub::TONE as i8)
        .lc1(volume.min(100) as i8)
        .lc2(frequency_hz as i16)
        .lc2(duration_ms as i16);
    DirectCommand::new(0, 0, b.into_bytes())
}

/// Parse a zero-terminated string out of reply globals (bytes after the first NUL are ignored).
pub fn parse_string(globals: &[u8]) -> String {
    let end = globals
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(globals.len());
    String::from_utf8_lossy(&globals[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_parse() {
        let mut g = 7.5f32.to_le_bytes().to_vec();
        g.push(64);
        assert_eq!(
            parse_battery(&g).unwrap(),
            Battery {
                voltage: 7.5,
                level_percent: 64
            }
        );
        assert!(parse_battery(&g[..4]).is_err());
    }

    #[test]
    fn ports_command_and_reply() {
        let c = ports();
        assert_eq!(c.globals, 76);
        // sensor port 1: GET_TYPEMODE 0 0 -> GV0(0), GV0(1); READSI 0 0 0 -1 -> GV0(4)
        assert_eq!(&c.code[..15], &[0x99, 0x05, 0x00, 0x00, 0x60, 0x61, 0x9D, 0x00, 0x00, 0x00, 0x3F, 0x64, 0x99, 0x05, 0x00]);
        let mut g = vec![0u8; 76];
        g[0] = device::TOUCH;
        g[4..8].copy_from_slice(&1.0f32.to_le_bytes());
        g[8] = device::NONE;
        g[12..16].copy_from_slice(&f32::NAN.to_le_bytes());
        g[16] = device::COLOR;
        g[17] = 2;
        g[20..24].copy_from_slice(&5.0f32.to_le_bytes());
        g[32] = device::LARGE_MOTOR;
        g[34] = (-40i8) as u8;
        g[36..40].copy_from_slice(&(-720i32).to_le_bytes());
        g[56] = device::NONE;
        g[68..72].copy_from_slice(&7.5f32.to_le_bytes());
        g[72] = 64;
        let p = parse_ports(&g).unwrap();
        assert_eq!(p.sensors[0], SensorReading { device_type: 16, mode: 0, value: 1.0 });
        assert_eq!(p.sensors[1], SensorReading { device_type: 126, mode: 0, value: 0.0 });
        assert_eq!(p.sensors[2], SensorReading { device_type: 29, mode: 2, value: 5.0 });
        assert_eq!(p.motors[0], MotorReading { device_type: 7, speed: -40, degrees: -720 });
        assert_eq!(p.motors[3].device_type, 126);
        assert_eq!(p.battery, Battery { voltage: 7.5, level_percent: 64 });
        assert!(parse_ports(&g[..40]).is_err());
    }

    #[test]
    fn string_parse_stops_at_nul() {
        assert_eq!(parse_string(b"V1.10E\0garbage"), "V1.10E");
        assert_eq!(parse_string(b"EV3"), "EV3");
    }

    #[test]
    fn builders_have_expected_bytes() {
        assert_eq!(battery().code, vec![0x81, 0x01, 0x60, 0x81, 0x12, 0x64]);
        assert_eq!(firmware_version().code, vec![0x81, 0x0A, 0x10, 0x60]);
        assert_eq!(brick_name().code, vec![0xD3, 0x0D, 0x81, 0x20, 0x60]);
        assert!(run_program("").is_err());
        assert!(run_program(&"a".repeat(MAX_BRICK_FILENAME)).is_err());
    }
}
