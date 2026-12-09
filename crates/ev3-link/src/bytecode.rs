//! Tiny byte-code helper for direct commands: opcode numbers and the parameter
//! encodings `LC0/LC1/LC2/LC4/LCS`, `GV0/GV1/GV2`, `LV0/LV1/LV2`.
//!
//! Numbers are re-expressed from `lms2012/vm-source/bytecodes.h` (PRIMPAR_* macros and
//! opcode enums). This crate deliberately does not depend on the workspace's full
//! byte-code crate; it only needs the handful of instructions used for brick control.

use crate::error::{LinkError, Result};

/// Opcode numbers used by this crate.
pub mod op {
    /// opERROR
    pub const ERROR: u8 = 0x00;
    /// opNOP
    pub const NOP: u8 = 0x01;
    /// opPROGRAM_STOP (PAR16 slot)
    pub const PROGRAM_STOP: u8 = 0x02;
    /// opPROGRAM_START (PAR16 slot, PAR32 size, PAR32 ip, PAR8 debug)
    pub const PROGRAM_START: u8 = 0x03;
    /// opPROGRAM_INFO
    pub const PROGRAM_INFO: u8 = 0x0C;
    /// opMEMORY_READ
    pub const MEMORY_READ: u8 = 0x7F;
    /// opUI_BUTTON
    pub const UI_BUTTON: u8 = 0x83;
    /// opARRAY
    pub const ARRAY: u8 = 0xC1;
    /// opMEMORY_USAGE
    pub const MEMORY_USAGE: u8 = 0xC5;
    /// opMOVE32_32
    pub const MOVE32_32: u8 = 0x3A;
    /// opINFO
    pub const INFO: u8 = 0x7C;
    /// opUI_READ
    pub const UI_READ: u8 = 0x81;
    /// opUI_DRAW
    pub const UI_DRAW: u8 = 0x84;
    /// opSOUND
    pub const SOUND: u8 = 0x94;
    /// opINPUT_DEVICE
    pub const INPUT_DEVICE: u8 = 0x99;
    /// opINPUT_READSI
    pub const INPUT_READSI: u8 = 0x9D;
    /// opOUTPUT_READ
    pub const OUTPUT_READ: u8 = 0xA8;
    /// opOUTPUT_GET_COUNT
    pub const OUTPUT_GET_COUNT: u8 = 0xB3;
    /// opOUTPUT_STEP_SPEED
    pub const OUTPUT_STEP_SPEED: u8 = 0xAE;
    /// opFILE
    pub const FILE: u8 = 0xC0;
    /// opCOM_GET
    pub const COM_GET: u8 = 0xD3;
}

/// Sub-command numbers used by this crate.
pub mod sub {
    /// opFILE LOAD_IMAGE
    pub const LOAD_IMAGE: u8 = 8;
    /// opUI_READ GET_VBATT (DATAF volts)
    pub const GET_VBATT: u8 = 1;
    /// opUI_READ GET_IBATT (DATAF amps)
    pub const GET_IBATT: u8 = 2;
    /// opUI_READ GET_OS_VERS (string)
    pub const GET_OS_VERS: u8 = 3;
    /// opUI_READ GET_HW_VERS (string)
    pub const GET_HW_VERS: u8 = 9;
    /// opUI_READ GET_FW_VERS (string)
    pub const GET_FW_VERS: u8 = 10;
    /// opUI_READ GET_FW_BUILD (string)
    pub const GET_FW_BUILD: u8 = 11;
    /// opUI_READ GET_LBATT (DATA8 percent)
    pub const GET_LBATT: u8 = 18;
    /// opCOM_GET GET_BRICKNAME (string)
    pub const GET_BRICKNAME: u8 = 13;
    /// opSOUND BREAK
    pub const SOUND_BREAK: u8 = 0;
    /// opSOUND TONE
    pub const TONE: u8 = 1;
    /// opARRAY READ_CONTENT (program, handle, index, bytes -> bytes)
    pub const READ_CONTENT: u8 = 13;
    /// opARRAY READ_SIZE (program, handle -> bytes)
    pub const READ_SIZE: u8 = 15;
    /// opPROGRAM_INFO GET_STATUS
    pub const GET_STATUS: u8 = 22;
    /// opUI_BUTTON PRESSED
    pub const PRESSED: u8 = 9;
    /// opUI_READ GET_TBATT (DATAF, battery temperature rise)
    pub const GET_TBATT: u8 = 5;
    /// opUI_READ GET_IMOTOR (DATAF amps)
    pub const GET_IMOTOR: u8 = 7;
    /// opUI_READ GET_SDCARD (present, total, free)
    pub const GET_SDCARD: u8 = 30;
    /// opINFO GET_VOLUME
    pub const GET_VOLUME: u8 = 4;
    /// opINFO GET_MINUTES (sleep timer)
    pub const GET_MINUTES: u8 = 6;
    /// opINPUT_DEVICE GET_TYPEMODE
    pub const GET_TYPEMODE: u8 = 5;
    /// opINPUT_DEVICE READY_SI
    pub const READY_SI: u8 = 29;
    /// opUI_DRAW UPDATE
    pub const UPDATE: u8 = 0;
    /// opUI_DRAW FILLWINDOW
    pub const FILLWINDOW: u8 = 19;
    /// opUI_DRAW BMPFILE
    pub const BMPFILE: u8 = 28;
}

/// Program slot used for user programs (`USER_SLOT`).
pub const USER_SLOT: i32 = 1;

// PRIMPAR_* bits
const LONG: u8 = 0x80;
const VARIABLE: u8 = 0x40;
const GLOBAL: u8 = 0x20;
const HANDLE: u8 = 0x10;
const ADDR: u8 = 0x08;
const BYTES_MASK: u8 = 0x07;
const STRING_OLD: u8 = 0;
const ONE_BYTE: u8 = 1;
const TWO_BYTES: u8 = 2;
const FOUR_BYTES: u8 = 3;
const STRING: u8 = 4;
const LABEL: u8 = 0x20;

/// `LCS`: a zero-terminated string constant follows.
pub const LCS: u8 = LONG | STRING;

/// Byte-code writer. Methods append and return `&mut Self` for chaining.
///
/// ```
/// use ev3_link::bytecode::{op, Bytecode};
/// let mut b = Bytecode::new();
/// b.op(op::PROGRAM_STOP).lc0(1);
/// assert_eq!(b.bytes(), &[0x02, 0x01]);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bytecode {
    buf: Vec<u8>,
}

impl Bytecode {
    /// Empty program.
    pub fn new() -> Self {
        Self::default()
    }

    /// Append an opcode or sub-code byte as-is.
    pub fn op(&mut self, op: u8) -> &mut Self {
        self.buf.push(op);
        self
    }

    /// Append raw bytes (e.g. the data of opINIT_BYTES).
    pub fn raw(&mut self, bytes: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(bytes);
        self
    }

    /// `LC0(v)`: short constant, -32..=31. Out-of-range values are masked like the C macro.
    pub fn lc0(&mut self, v: i8) -> &mut Self {
        debug_assert!((-32..=31).contains(&v), "LC0 out of range: {v}");
        self.buf.push((v as u8) & 0x3F);
        self
    }

    /// `LC1(v)`: one-byte constant.
    pub fn lc1(&mut self, v: i8) -> &mut Self {
        self.buf.extend_from_slice(&[LONG | ONE_BYTE, v as u8]);
        self
    }

    /// `LC2(v)`: two-byte constant (little endian).
    pub fn lc2(&mut self, v: i16) -> &mut Self {
        self.buf.push(LONG | TWO_BYTES);
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }

    /// `LC4(v)`: four-byte constant (little endian).
    pub fn lc4(&mut self, v: i32) -> &mut Self {
        self.buf.push(LONG | FOUR_BYTES);
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }

    /// Shortest constant encoding for `v`.
    pub fn lc(&mut self, v: i32) -> &mut Self {
        if (-32..=31).contains(&v) {
            self.lc0(v as i8)
        } else if (-128..=127).contains(&v) {
            self.lc1(v as i8)
        } else if (-32768..=32767).contains(&v) {
            self.lc2(v as i16)
        } else {
            self.lc4(v)
        }
    }

    /// `LCS` + bytes + 0: string constant. Fails on an interior NUL.
    pub fn lcs(&mut self, s: &str) -> Result<&mut Self> {
        if s.as_bytes().contains(&0) {
            return Err(LinkError::Protocol("string constant contains NUL".into()));
        }
        self.buf.push(LCS);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
        Ok(self)
    }

    /// `GV0(i)`: global variable at offset 0..=31.
    pub fn gv0(&mut self, offset: u8) -> &mut Self {
        debug_assert!(offset <= 31, "GV0 offset out of range: {offset}");
        self.buf.push((offset & 0x1F) | VARIABLE | GLOBAL);
        self
    }

    /// `GV1(i)`: global variable, one-byte offset.
    pub fn gv1(&mut self, offset: u8) -> &mut Self {
        self.buf
            .extend_from_slice(&[LONG | VARIABLE | GLOBAL | ONE_BYTE, offset]);
        self
    }

    /// `GV2(i)`: global variable, two-byte offset.
    pub fn gv2(&mut self, offset: u16) -> &mut Self {
        self.buf.push(LONG | VARIABLE | GLOBAL | TWO_BYTES);
        self.buf.extend_from_slice(&offset.to_le_bytes());
        self
    }

    /// Shortest global-variable encoding.
    pub fn gv(&mut self, offset: u16) -> &mut Self {
        match offset {
            0..=31 => self.gv0(offset as u8),
            32..=255 => self.gv1(offset as u8),
            _ => self.gv2(offset),
        }
    }

    /// `LV0(i)`: local variable at offset 0..=31.
    pub fn lv0(&mut self, offset: u8) -> &mut Self {
        debug_assert!(offset <= 31, "LV0 offset out of range: {offset}");
        self.buf.push((offset & 0x1F) | VARIABLE);
        self
    }

    /// `LV1(i)`: local variable, one-byte offset.
    pub fn lv1(&mut self, offset: u8) -> &mut Self {
        self.buf
            .extend_from_slice(&[LONG | VARIABLE | ONE_BYTE, offset]);
        self
    }

    /// Shortest local-variable encoding (locals are at most 63 bytes).
    pub fn lv(&mut self, offset: u8) -> &mut Self {
        if offset <= 31 {
            self.lv0(offset)
        } else {
            self.lv1(offset)
        }
    }

    /// The bytes written so far.
    pub fn bytes(&self) -> &[u8] {
        &self.buf
    }

    /// Finish and take the bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
}

/// A decoded instruction parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Param {
    /// Constant (LC0/LC1/LC2/LC4).
    Const(i32),
    /// String constant (LCS, or the old 0x80 string form shown in c_com.h examples).
    Str(String),
    /// Local variable at byte offset.
    Local(u32),
    /// Global variable at byte offset.
    Global(u32),
}

/// Decode one parameter at `*pos`, advancing `*pos`. Handles / addresses / labels are
/// reported as errors (direct commands built by this crate never use them).
pub fn decode_param(code: &[u8], pos: &mut usize) -> Result<Param> {
    let eof = || LinkError::Protocol("byte code ends inside a parameter".into());
    let first = *code.get(*pos).ok_or_else(eof)?;
    *pos += 1;
    if first & LONG == 0 {
        return Ok(if first & VARIABLE == 0 {
            let v = (first & 0x3F) as i32;
            Param::Const(if v & 0x20 != 0 { v - 0x40 } else { v })
        } else if first & GLOBAL != 0 {
            Param::Global((first & 0x1F) as u32)
        } else {
            Param::Local((first & 0x1F) as u32)
        });
    }
    let mut take = |n: usize| -> Result<&[u8]> {
        let s = code.get(*pos..*pos + n).ok_or_else(eof)?;
        *pos += n;
        Ok(s)
    };
    let kind = first & BYTES_MASK;
    if first & VARIABLE == 0 {
        if first & LABEL != 0 {
            return Err(LinkError::Protocol(
                "labels are not supported in direct commands".into(),
            ));
        }
        match kind {
            ONE_BYTE => Ok(Param::Const(take(1)?[0] as i8 as i32)),
            TWO_BYTES => {
                let b = take(2)?;
                Ok(Param::Const(i16::from_le_bytes([b[0], b[1]]) as i32))
            }
            FOUR_BYTES => {
                let b = take(4)?;
                Ok(Param::Const(i32::from_le_bytes([b[0], b[1], b[2], b[3]])))
            }
            STRING | STRING_OLD => {
                let rest = code.get(*pos..).ok_or_else(eof)?;
                let end = rest.iter().position(|&b| b == 0).ok_or_else(eof)?;
                let s = String::from_utf8_lossy(&rest[..end]).into_owned();
                *pos += end + 1;
                Ok(Param::Str(s))
            }
            other => Err(LinkError::Protocol(format!(
                "unknown constant size code {other}"
            ))),
        }
    } else {
        if first & (HANDLE | ADDR) != 0 {
            return Err(LinkError::Protocol(
                "handle/address parameters are not supported".into(),
            ));
        }
        let idx = match kind {
            ONE_BYTE => take(1)?[0] as u32,
            TWO_BYTES => {
                let b = take(2)?;
                u16::from_le_bytes([b[0], b[1]]) as u32
            }
            FOUR_BYTES => {
                let b = take(4)?;
                u32::from_le_bytes([b[0], b[1], b[2], b[3]])
            }
            other => {
                return Err(LinkError::Protocol(format!(
                    "unknown variable size code {other}"
                )))
            }
        };
        Ok(if first & GLOBAL != 0 {
            Param::Global(idx)
        } else {
            Param::Local(idx)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings_match_bytecodes_h_macros() {
        let mut b = Bytecode::new();
        b.lc0(0).lc0(31).lc0(-1).lc0(-32);
        assert_eq!(b.bytes(), &[0x00, 0x1F, 0x3F, 0x20]);
        let mut b = Bytecode::new();
        b.lc1(50).lc2(900).lc4(1);
        assert_eq!(b.bytes(), &[0x81, 0x32, 0x82, 0x84, 0x03, 0x83, 1, 0, 0, 0]);
        let mut b = Bytecode::new();
        b.gv0(0).gv0(4).gv1(200).gv2(0x0102).lv0(4).lv1(40);
        assert_eq!(
            b.bytes(),
            &[0x60, 0x64, 0xE1, 200, 0xE2, 0x02, 0x01, 0x44, 0xC1, 40]
        );
        let mut b = Bytecode::new();
        b.lcs("ui").unwrap();
        assert_eq!(b.bytes(), &[0x84, b'u', b'i', 0]);
    }

    #[test]
    fn lc_picks_shortest() {
        let len = |v| {
            let mut b = Bytecode::new();
            b.lc(v);
            b.bytes().len()
        };
        assert_eq!(
            (len(-32), len(31), len(32), len(-129), len(40000)),
            (1, 1, 2, 3, 5)
        );
    }

    #[test]
    fn decode_round_trips() {
        let mut b = Bytecode::new();
        b.lc(-5)
            .lc(100)
            .lc(-1000)
            .lc(1 << 20)
            .gv(3)
            .gv(300)
            .lv(2)
            .lv(40);
        b.lcs("../prjs/x.rbf").unwrap();
        let code = b.into_bytes();
        let mut pos = 0;
        let mut got = Vec::new();
        while pos < code.len() {
            got.push(decode_param(&code, &mut pos).unwrap());
        }
        assert_eq!(
            got,
            vec![
                Param::Const(-5),
                Param::Const(100),
                Param::Const(-1000),
                Param::Const(1 << 20),
                Param::Global(3),
                Param::Global(300),
                Param::Local(2),
                Param::Local(40),
                Param::Str("../prjs/x.rbf".into()),
            ]
        );
    }

    #[test]
    fn decode_old_string_form() {
        // c_com.h opPROGRAM_START example uses 0x80 in front of the path.
        let code = [0x80, b'a', 0];
        let mut pos = 0;
        assert_eq!(
            decode_param(&code, &mut pos).unwrap(),
            Param::Str("a".into())
        );
        assert!(decode_param(&[0x82, 1], &mut 0).is_err());
    }
}
