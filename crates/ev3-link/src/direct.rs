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

/// The brick's six buttons and whether a user program runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrickButtons {
    /// up, enter (centre), down, right, left, back: held right now
    pub buttons: [bool; 6],
    /// Raw status of the user program slot (lms2012.h `OBJSTAT`: 0x10 running, 0x20 waiting,
    /// 0x40 stopped, 0x80 halted).
    pub program: u8,
    /// `program` says a user program is loaded and not stopped.
    pub running: bool,
}

/// `OBJSTAT` STOPPED.
pub const PROGRAM_STOPPED: u8 = 0x40;

/// Buttons and program status: `opUI_BUTTON PRESSED n -> GV(n-1)` for n = 1..6 (bytecodes.h
/// button numbers: 1 up, 2 enter, 3 down, 4 right, 5 left, 6 back; PRESSED reads the state
/// and consumes nothing) and `opPROGRAM_INFO GET_STATUS USER_SLOT -> GV(6)`.
pub fn buttons() -> DirectCommand {
    let mut b = Bytecode::new();
    for n in 1..=6u16 {
        b.op(op::UI_BUTTON).lc0(sub::PRESSED as i8).lc0(n as i8).gv(n - 1);
    }
    b.op(op::PROGRAM_INFO).lc0(sub::GET_STATUS as i8).lc0(USER_SLOT as i8).gv(6);
    DirectCommand::new(7, 0, b.into_bytes())
}

/// Parse the globals of a [`buttons`] reply.
pub fn parse_buttons(globals: &[u8]) -> Result<BrickButtons> {
    if globals.len() < 7 {
        return Err(LinkError::Protocol(format!("buttons reply too short ({} bytes)", globals.len())));
    }
    let mut buttons = [false; 6];
    for (i, b) in buttons.iter_mut().enumerate() {
        *b = globals[i] != 0;
    }
    let program = globals[6];
    Ok(BrickButtons { buttons, program, running: program != 0 && program != PROGRAM_STOPPED })
}

/// Slow-changing facts about the brick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemInfo {
    /// Hardware version, e.g. `V0.60`.
    pub hardware: String,
    /// Operating system, e.g. `Linux 2.6.33-rc4`.
    pub os: String,
    /// Firmware build number.
    pub firmware_build: String,
    /// Current drawn from the battery, amps.
    pub battery_current: f32,
    /// Battery temperature rise as the firmware estimates it, degrees C.
    pub battery_temp: f32,
    /// Current into the motors, amps.
    pub motor_current: f32,
    /// User memory, KB.
    pub memory_total_kb: i32,
    /// Free user memory, KB.
    pub memory_free_kb: i32,
    /// A microSD card is in the slot.
    pub sd_present: bool,
    /// Size of the card, KB.
    pub sd_total_kb: i32,
    /// Free on the card, KB.
    pub sd_free_kb: i32,
    /// Speaker volume 0..100.
    pub volume: u8,
    /// Minutes until the brick switches itself off (0 = never).
    pub sleep_minutes: u8,
}

/// Global bytes of a [`system_info`] reply.
pub const INFO_BYTES: u16 = 100;

/// Versions, currents, memory, SD card, volume and sleep timer in one command (opUI_READ
/// GET_HW_VERS / GET_OS_VERS / GET_FW_BUILD / GET_IBATT / GET_TBATT / GET_IMOTOR / GET_SDCARD,
/// opMEMORY_USAGE, opINFO GET_VOLUME / GET_MINUTES).
pub fn system_info() -> DirectCommand {
    let mut b = Bytecode::new();
    b.op(op::UI_READ).lc0(sub::GET_HW_VERS as i8).lc(16).gv(0);
    b.op(op::UI_READ).lc0(sub::GET_OS_VERS as i8).lc(32).gv(16);
    b.op(op::UI_READ).lc0(sub::GET_FW_BUILD as i8).lc(16).gv(48);
    b.op(op::UI_READ).lc0(sub::GET_IBATT as i8).gv(64);
    b.op(op::UI_READ).lc0(sub::GET_TBATT as i8).gv(68);
    b.op(op::UI_READ).lc0(sub::GET_IMOTOR as i8).gv(72);
    b.op(op::MEMORY_USAGE).gv(76).gv(80);
    b.op(op::UI_READ).lc0(sub::GET_SDCARD as i8).gv(84).gv(88).gv(92);
    b.op(op::INFO).lc0(sub::GET_VOLUME as i8).gv(96);
    b.op(op::INFO).lc0(sub::GET_MINUTES as i8).gv(97);
    DirectCommand::new(INFO_BYTES, 0, b.into_bytes())
}

/// Parse the globals of a [`system_info`] reply.
pub fn parse_system_info(globals: &[u8]) -> Result<SystemInfo> {
    if globals.len() < 98 {
        return Err(LinkError::Protocol(format!("info reply too short ({} bytes)", globals.len())));
    }
    let f = |at: usize| {
        let v = f32::from_le_bytes([globals[at], globals[at + 1], globals[at + 2], globals[at + 3]]);
        if v.is_finite() {
            v
        } else {
            0.0
        }
    };
    let i = |at: usize| i32::from_le_bytes([globals[at], globals[at + 1], globals[at + 2], globals[at + 3]]);
    Ok(SystemInfo {
        hardware: parse_string(&globals[0..16]),
        os: parse_string(&globals[16..48]),
        firmware_build: parse_string(&globals[48..64]),
        battery_current: f(64),
        battery_temp: f(68),
        motor_current: f(72),
        memory_total_kb: i(76),
        memory_free_kb: i(80),
        sd_present: globals[84] != 0,
        sd_total_kb: i(88),
        sd_free_kb: i(92),
        volume: globals[96],
        sleep_minutes: globals[97],
    })
}

/// Most bytes one [`memory_read`] asks for (the reply must fit one packet).
pub const MEMORY_CHUNK: u16 = 512;

/// Read `size` bytes of the running user program's global variables from `offset`:
/// `opPROGRAM_INFO GET_STATUS USER_SLOT -> GV0(0)`, then `opMEMORY_READ USER_SLOT 0 offset size
/// -> GV0(1)` (lms2012.c `MemoryRead`: object 0 = the globals). The status comes along because
/// MEMORY_READ writes nothing for a stopped program and the reply buffer is not cleared between
/// commands: without it, old bytes would look like variables. Parse with [`parse_memory`].
pub fn memory_read(offset: u32, size: u16) -> DirectCommand {
    let size = size.min(MEMORY_CHUNK);
    let mut b = Bytecode::new();
    b.op(op::PROGRAM_INFO).lc0(sub::GET_STATUS as i8).lc0(USER_SLOT as i8).gv(0);
    b.op(op::MEMORY_READ).lc0(USER_SLOT as i8).lc0(0).lc(offset as i32).lc(size as i32).gv(1);
    DirectCommand::new(size + 1, 0, b.into_bytes())
}

/// The bytes of a [`memory_read`] reply, or `None` when no program runs.
pub fn parse_memory(globals: &[u8], size: u16) -> Result<Option<&[u8]>> {
    if globals.len() < size as usize + 1 {
        return Err(LinkError::Protocol(format!("memory reply too short ({} bytes)", globals.len())));
    }
    Ok((globals[0] != 0 && globals[0] != PROGRAM_STOPPED).then(|| &globals[1..=size as usize]))
}

/// Items of a list read per [`lists`] command (the first ones; the length is always whole).
pub const LIST_ITEMS: usize = 16;
/// Lists one [`lists`] command asks for (the reply must fit one packet).
pub const LISTS_PER_COMMAND: usize = 12;
const LIST_SLOT: usize = 4 + 4 * LIST_ITEMS;

/// A list of numbers of the running program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListValue {
    /// Items in the list.
    pub length: u32,
    /// The first [`LIST_ITEMS`] of them.
    pub items: Vec<f32>,
}

/// Length and first items of the user program's arrays `handles` (at most
/// [`LISTS_PER_COMMAND`]): for each, `opARRAY READ_SIZE USER_SLOT handle -> GV` and `opARRAY
/// READ_CONTENT USER_SLOT handle 0 64 -> GV` (c_memory.c: both take the program whose array it
/// is, and READ_CONTENT fills what lies past the end with 0). A handle that is no array makes the
/// whole command fail.
pub fn lists(handles: &[u16]) -> DirectCommand {
    let handles = &handles[..handles.len().min(LISTS_PER_COMMAND)];
    let mut b = Bytecode::new();
    for (i, h) in handles.iter().enumerate() {
        let at = (i * LIST_SLOT) as u16;
        b.op(op::ARRAY).lc0(sub::READ_SIZE as i8).lc0(USER_SLOT as i8).lc(*h as i32).gv(at);
        b.op(op::ARRAY).lc0(sub::READ_CONTENT as i8).lc0(USER_SLOT as i8).lc(*h as i32).lc0(0).lc((4 * LIST_ITEMS) as i32).gv(at + 4);
    }
    DirectCommand::new((handles.len() * LIST_SLOT) as u16, 0, b.into_bytes())
}

/// Parse the globals of a [`lists`] reply for `n` handles (items are 4-byte floats).
pub fn parse_lists(globals: &[u8], n: usize) -> Result<Vec<ListValue>> {
    if globals.len() < n * LIST_SLOT {
        return Err(LinkError::Protocol(format!("lists reply too short ({} bytes)", globals.len())));
    }
    Ok((0..n)
        .map(|i| {
            let g = &globals[i * LIST_SLOT..(i + 1) * LIST_SLOT];
            let length = (i32::from_le_bytes([g[0], g[1], g[2], g[3]]).max(0) / 4) as u32;
            let items = g[4..].as_chunks::<4>().0.iter().take((length as usize).min(LIST_ITEMS)).map(|c| f32::from_le_bytes(*c)).collect();
            ListValue { length, items }
        })
        .collect())
}

/// Put the sensor on port `port` (0..3) into `mode` and read it there: `opINPUT_READSI 0 port
/// 0 mode -> GV0(0)`. This CHANGES the sensor's mode: a running program that expects another
/// mode reads different numbers afterwards.
pub fn sensor_mode(port: u8, mode: u8) -> DirectCommand {
    let mut b = Bytecode::new();
    b.op(op::INPUT_READSI).lc0(0).lc0((port & 3) as i8).lc0(0).lc0((mode & 7) as i8).gv(0);
    DirectCommand::new(4, 0, b.into_bytes())
}

/// Device file of the brick's LCD (lms2012.h `LCD_DEVICE_NAME`).
pub const SCREEN_FILE: &str = "/dev/fb0";
/// LCD size.
pub const SCREEN_W: usize = 178;
/// LCD height.
pub const SCREEN_H: usize = 128;
/// Bytes of the frame buffer: 128 rows of 60 bytes, three pixels in each byte.
pub const SCREEN_BYTES: usize = 60 * SCREEN_H;

/// The frame buffer as 178 x 128 bytes (1 = dark), or `None` when it is not one. Format from
/// d_lcd.c `dLcdExec`: each byte holds three pixels, first pixel in the top bits (0xE0), then
/// 0x1C, then 0x03; 60 bytes per row.
pub fn decode_screen(fb: &[u8]) -> Option<Vec<u8>> {
    if fb.len() < SCREEN_BYTES {
        return None;
    }
    let mut out = vec![0u8; SCREEN_W * SCREEN_H];
    for y in 0..SCREEN_H {
        for x in 0..SCREEN_W {
            let byte = fb[y * 60 + x / 3];
            let mask = [0xE0u8, 0x1C, 0x03][x % 3];
            out[y * SCREEN_W + x] = u8::from(byte & mask != 0);
        }
    }
    Some(out)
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
    fn buttons_info_memory_screen() {
        let c = buttons();
        assert_eq!(&c.code[..8], &[0x83, 0x09, 0x01, 0x60, 0x83, 0x09, 0x02, 0x61]);
        assert_eq!(&c.code[c.code.len() - 4..], &[0x0C, 0x16, 0x01, 0x66]);
        let b = parse_buttons(&[0, 1, 0, 0, 0, 1, 0x10]).unwrap();
        assert_eq!((b.buttons, b.running), ([false, true, false, false, false, true], true));
        assert!(!parse_buttons(&[0, 0, 0, 0, 0, 0, 0x40]).unwrap().running);
        assert!(!parse_buttons(&[0; 7]).unwrap().running);
        assert!(parse_buttons(&[0; 6]).is_err());

        assert_eq!(system_info().globals, 100);
        let mut g = vec![0u8; 100];
        g[..5].copy_from_slice(b"V0.60");
        g[16..21].copy_from_slice(b"Linux");
        g[64..68].copy_from_slice(&0.18f32.to_le_bytes());
        g[76..80].copy_from_slice(&5000i32.to_le_bytes());
        g[80..84].copy_from_slice(&4200i32.to_le_bytes());
        g[84] = 1;
        g[96] = 60;
        g[97] = 30;
        let i = parse_system_info(&g).unwrap();
        assert_eq!((i.hardware.as_str(), i.os.as_str(), i.memory_free_kb, i.sd_present, i.volume, i.sleep_minutes), ("V0.60", "Linux", 4200, true, 60, 30));
        assert!((i.battery_current - 0.18).abs() < 1e-6);

        // MEMORY_READ 1 0 LC1(40) LC1(64) GV0(0)
        assert_eq!(memory_read(40, 64).code, vec![0x0C, 0x16, 0x01, 0x60, 0x7F, 0x01, 0x00, 0x81, 40, 0x81, 64, 0x61]);
        assert_eq!(memory_read(0, 9999).globals, MEMORY_CHUNK + 1);
        assert_eq!(parse_memory(&[0x10, 7, 8, 9], 3).unwrap(), Some(&[7u8, 8, 9][..]));
        assert_eq!(parse_memory(&[0x40, 7, 8, 9], 3).unwrap(), None);
        assert!(parse_memory(&[0x10, 7], 3).is_err());
        // ARRAY READ_SIZE 1 LC1(300 -> LC2) GV0(0); ARRAY READ_CONTENT 1 h 0 LC1(64) GV0(4)
        let c = lists(&[5]);
        assert_eq!(c.code, vec![0xC1, 15, 1, 5, 0x60, 0xC1, 13, 1, 5, 0, 0x81, 64, 0x64]);
        assert_eq!((c.globals, lists(&[1; 40]).globals), (68, 12 * 68));
        let mut g = vec![0u8; 136];
        g[0..4].copy_from_slice(&8i32.to_le_bytes());
        g[4..8].copy_from_slice(&1.5f32.to_le_bytes());
        g[8..12].copy_from_slice(&(-2.0f32).to_le_bytes());
        g[68..72].copy_from_slice(&400i32.to_le_bytes());
        let l = parse_lists(&g, 2).unwrap();
        assert_eq!(l[0], ListValue { length: 2, items: vec![1.5, -2.0] });
        assert_eq!((l[1].length, l[1].items.len()), (100, 16));
        assert!(parse_lists(&g, 3).is_err());
        assert_eq!(sensor_mode(2, 1).code, vec![0x9D, 0x00, 0x02, 0x00, 0x01, 0x60]);

        let mut fb = vec![0u8; SCREEN_BYTES];
        fb[0] = 0xE0; // pixel (0, 0)
        fb[60 + 1] = 0x1C; // pixel (4, 1)
        fb[127 * 60 + 59] = 0x03; // pixel (179, 127): outside the 178 columns
        fb[127 * 60 + 59 - 1] = 0x03; // pixel (176, 127)
        let s = decode_screen(&fb).unwrap();
        assert_eq!((s[0], s[1], s[178 + 4], s[127 * 178 + 176], s.iter().map(|v| *v as u32).sum::<u32>()), (1, 0, 1, 1, 3));
        assert!(decode_screen(&fb[..100]).is_none());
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
