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
