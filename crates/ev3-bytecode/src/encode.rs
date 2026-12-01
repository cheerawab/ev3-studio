//! Parameter encoding (Firmware Developer Kit "parameter encoding", lms2012 `PrimParPointer`)
//! and a code builder with labels.
//!
//! Size choices follow LEGO's assembler (`assembler.jar`, `make-LC`): the smallest signed form
//! that fits (LC0 -31..31, LC1 -127..127, LC2 -32767..32767, else LC4). Labels are always
//! encoded as LC2 relative offsets (`0x82 lo hi`), relative to the byte after the offset.

use serde::{Deserialize, Serialize};

/// String constant prefix. The firmware accepts both; LEGO's assembler writes `0x80`
/// (PRIMPAR_STRING_OLD), the Firmware Developer Kit documents `LCS` = `0x84`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StrPrefix {
    /// 0x80 – byte-identical to LEGO's assembler output.
    Old,
    /// 0x84 – `LCS` as documented.
    #[default]
    Lcs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Label(pub u32);

/// One encoded instruction parameter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Operand {
    /// Integer constant (LC0/LC1/LC2/LC4).
    Int(i32),
    /// Float constant: encoded as the integer of its IEEE bits (the VM does not convert).
    Float(f32),
    /// Zero-terminated string constant.
    Str(String),
    /// Local variable at byte offset.
    Local(u32),
    /// Global variable at byte offset.
    Global(u32),
    /// Handle stored in a local (`@name`): the VM dereferences the array memory.
    LocalHandle(u32),
    GlobalHandle(u32),
    /// Address stored in a local (`&name`).
    LocalAddr(u32),
    GlobalAddr(u32),
    /// Relative jump target.
    Label(Label),
    /// Raw bytes (used by the `.lms` assembler for object ids, like LEGO's assembler).
    Raw(Vec<u8>),
}

/// LEGO assembler `make-LC`: constant with the smallest signed encoding.
pub fn lc(n: i32, out: &mut Vec<u8>) {
    if n > -32 && n < 32 {
        out.push((n & 0x3F) as u8);
    } else if n > -128 && n < 128 {
        out.push(0x81);
        out.push(n as u8);
    } else if n > -32768 && n < 32768 {
        out.push(0x82);
        out.extend_from_slice(&(n as i16).to_le_bytes());
    } else {
        out.push(0x83);
        out.extend_from_slice(&n.to_le_bytes());
    }
}

/// Variable reference: `make-LC(offset)` with the variable bits added to the first byte.
fn var(n: u32, bits: u8, out: &mut Vec<u8>) {
    let start = out.len();
    lc(n as i32, out);
    out[start] = out[start].wrapping_add(bits);
}

/// LEGO assembler `make-hnd`.
fn hnd(n: u32, bits: u8, out: &mut Vec<u8>) {
    let n = n as i32;
    if n > -128 && n < 128 {
        out.push(0x91 + bits);
        out.push(n as u8);
    } else {
        out.push(0x92 + bits);
        out.push((n & 0xFF) as u8);
        out.push(((n >> 8) & 0xFF) as u8);
    }
}

/// LEGO assembler `make-adr`.
fn adr(n: u32, bits: u8, out: &mut Vec<u8>) {
    let n = n as i32;
    if n > -128 && n < 128 {
        out.push(0x89 + bits);
        out.push(n as u8);
    } else if n > -32768 && n < 32768 {
        out.push(0x8A + bits);
        out.extend_from_slice(&(n as i16).to_le_bytes());
    } else {
        out.push(0x8B + bits);
        out.extend_from_slice(&n.to_le_bytes());
    }
}

/// Encodes one operand (labels are written as a placeholder `0x82 0 0`).
pub fn encode_operand(op: &Operand, prefix: StrPrefix, out: &mut Vec<u8>) {
    match op {
        Operand::Int(n) => lc(*n, out),
        Operand::Float(f) => lc(f.to_bits() as i32, out),
        Operand::Str(s) => {
            out.push(match prefix {
                StrPrefix::Old => 0x80,
                StrPrefix::Lcs => 0x84,
            });
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        }
        Operand::Local(n) => var(*n, 0x40, out),
        Operand::Global(n) => var(*n, 0x60, out),
        Operand::LocalHandle(n) => hnd(*n, 0x40, out),
        Operand::GlobalHandle(n) => hnd(*n, 0x60, out),
        Operand::LocalAddr(n) => adr(*n, 0x40, out),
        Operand::GlobalAddr(n) => adr(*n, 0x60, out),
        Operand::Label(_) => out.extend_from_slice(&[0x82, 0, 0]),
        Operand::Raw(b) => out.extend_from_slice(b),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeError {
    UndefinedLabel(Label),
    JumpTooFar(Label),
}

impl std::fmt::Display for CodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CodeError::UndefinedLabel(l) => write!(f, "label {} is never placed", l.0),
            CodeError::JumpTooFar(l) => write!(f, "jump to label {} is out of 16-bit range", l.0),
        }
    }
}
impl std::error::Error for CodeError {}

/// Byte code of one object, with forward/backward labels.
#[derive(Debug, Clone, Default)]
pub struct Code {
    pub bytes: Vec<u8>,
    pub prefix: StrPrefix,
    labels: Vec<Option<usize>>,
    fixups: Vec<(usize, Label)>,
}

impl Code {
    pub fn new(prefix: StrPrefix) -> Self {
        Code { prefix, ..Default::default() }
    }
    pub fn new_label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() as u32 - 1)
    }
    /// Places `l` at the current position.
    pub fn place(&mut self, l: Label) {
        self.labels[l.0 as usize] = Some(self.bytes.len());
    }
    pub fn pos(&self) -> usize {
        self.bytes.len()
    }
    pub fn raw(&mut self, b: &[u8]) {
        self.bytes.extend_from_slice(b);
    }
    /// Emits opcode + operands.
    pub fn emit(&mut self, opcode: u8, args: &[Operand]) {
        self.bytes.push(opcode);
        for a in args {
            if let Operand::Label(l) = a {
                self.fixups.push((self.bytes.len(), *l));
            }
            encode_operand(a, self.prefix, &mut self.bytes);
        }
    }
    /// Resolves labels and returns the bytes.
    pub fn finish(mut self) -> Result<Vec<u8>, CodeError> {
        for (pos, l) in std::mem::take(&mut self.fixups) {
            let target = self.labels.get(l.0 as usize).copied().flatten().ok_or(CodeError::UndefinedLabel(l))?;
            let off = target as i64 - (pos as i64 + 3);
            if off < i16::MIN as i64 || off > i16::MAX as i64 {
                return Err(CodeError::JumpTooFar(l));
            }
            let b = (off as i16).to_le_bytes();
            self.bytes[pos + 1] = b[0];
            self.bytes[pos + 2] = b[1];
        }
        Ok(self.bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn enc(o: Operand) -> Vec<u8> {
        let mut v = vec![];
        encode_operand(&o, StrPrefix::Lcs, &mut v);
        v
    }
    #[test]
    fn constants() {
        assert_eq!(enc(Operand::Int(5)), vec![0x05]);
        assert_eq!(enc(Operand::Int(-1)), vec![0x3F]);
        assert_eq!(enc(Operand::Int(31)), vec![0x1F]);
        assert_eq!(enc(Operand::Int(32)), vec![0x81, 32]);
        assert_eq!(enc(Operand::Int(-100)), vec![0x81, 0x9C]);
        assert_eq!(enc(Operand::Int(1000)), vec![0x82, 0xE8, 0x03]);
        assert_eq!(enc(Operand::Int(100000)), vec![0x83, 0xA0, 0x86, 0x01, 0x00]);
        assert_eq!(enc(Operand::Float(0.0)), vec![0x00]);
        assert_eq!(enc(Operand::Float(1.0)), vec![0x83, 0x00, 0x00, 0x80, 0x3F]);
        assert_eq!(enc(Operand::Str("Hi".into())), vec![0x84, b'H', b'i', 0]);
    }
    #[test]
    fn variables() {
        assert_eq!(enc(Operand::Local(0)), vec![0x40]);
        assert_eq!(enc(Operand::Local(4)), vec![0x44]);
        assert_eq!(enc(Operand::Global(3)), vec![0x63]);
        assert_eq!(enc(Operand::Global(40)), vec![0xE1, 40]);
        assert_eq!(enc(Operand::Local(200)), vec![0xC2, 200, 0]);
        assert_eq!(enc(Operand::GlobalHandle(4)), vec![0xF1, 4]);
        assert_eq!(enc(Operand::LocalHandle(4)), vec![0xD1, 4]);
    }
    #[test]
    fn labels_backward_and_forward() {
        let mut c = Code::new(StrPrefix::Lcs);
        let top = c.new_label();
        let end = c.new_label();
        c.place(top);
        c.emit(0x10, &[Operand::Local(0), Operand::Int(1), Operand::Local(0)]);
        c.emit(0x41, &[Operand::Local(0), Operand::Label(end)]);
        c.emit(0x40, &[Operand::Label(top)]);
        c.place(end);
        let b = c.finish().unwrap();
        // ADD8 (4 bytes); JR_FALSE flag +4 (skips the JR); JR -13 (back to 0)
        assert_eq!(b, vec![0x10, 0x40, 0x01, 0x40, 0x41, 0x40, 0x82, 4, 0, 0x40, 0x82, 0xF3, 0xFF]);
    }
}
