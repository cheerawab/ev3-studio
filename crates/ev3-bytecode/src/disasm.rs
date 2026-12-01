//! Operand decoding (mirrors lms2012 `PrimParPointer`) and a disassembler.

use crate::image::{parse_header, ImageError};
use crate::opcodes::{op_def, sub_def, Par};
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decoded {
    Const(i32),
    Str(Vec<u8>),
    Local(u32),
    Global(u32),
    LocalHandle(u32),
    GlobalHandle(u32),
    LocalAddr(u32),
    GlobalAddr(u32),
    /// Old-style label number (`LAB1`).
    LabelNo(u8),
}

impl Decoded {
    pub fn const_value(&self) -> Option<i32> {
        match self {
            Decoded::Const(v) => Some(*v),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError(pub usize);

/// Decodes the operand at `pos`; returns it and the position after it.
pub fn decode_operand(b: &[u8], pos: usize) -> Result<(Decoded, usize), DecodeError> {
    let get = |i: usize| b.get(i).copied().ok_or(DecodeError(i));
    let d = get(pos)?;
    let mut p = pos + 1;
    if d & 0x80 != 0 {
        let read_n = |p: &mut usize, n: usize| -> Result<u32, DecodeError> {
            let mut v: u32 = 0;
            for k in 0..n {
                v |= (get(*p)? as u32) << (8 * k);
                *p += 1;
            }
            Ok(v)
        };
        let nbytes = match d & 0x07 {
            1 => 1,
            2 => 2,
            3 => 4,
            _ => 0,
        };
        let base = if d & 0x40 != 0 {
            let v = read_n(&mut p, nbytes)?;
            if d & 0x20 != 0 {
                Decoded::Global(v)
            } else {
                Decoded::Local(v)
            }
        } else if d & 0x20 != 0 {
            Decoded::LabelNo(read_n(&mut p, 1)? as u8)
        } else if nbytes == 0 {
            let start = p;
            while get(p)? != 0 {
                p += 1;
            }
            p += 1;
            Decoded::Str(b[start..p - 1].to_vec())
        } else {
            let v = read_n(&mut p, nbytes)?;
            let v = match nbytes {
                1 => v as u8 as i8 as i32,
                2 => v as u16 as i16 as i32,
                _ => v as i32,
            };
            Decoded::Const(v)
        };
        let out = if d & 0x10 != 0 {
            match base {
                Decoded::Local(v) => Decoded::LocalHandle(v),
                Decoded::Global(v) => Decoded::GlobalHandle(v),
                other => other,
            }
        } else if d & 0x08 != 0 {
            match base {
                Decoded::Local(v) => Decoded::LocalAddr(v),
                Decoded::Global(v) => Decoded::GlobalAddr(v),
                other => other,
            }
        } else {
            base
        };
        Ok((out, p))
    } else if d & 0x40 != 0 {
        let idx = (d & 0x1F) as u32;
        Ok((if d & 0x20 != 0 { Decoded::Global(idx) } else { Decoded::Local(idx) }, p))
    } else {
        let mut v = (d & 0x3F) as i32;
        if d & 0x20 != 0 {
            v |= !0x3F;
        }
        Ok((Decoded::Const(v), p))
    }
}

/// One decoded instruction.
#[derive(Clone, Debug, PartialEq)]
pub struct Instr {
    pub pos: usize,
    pub len: usize,
    pub opcode: u8,
    pub name: String,
    pub sub: Option<String>,
    /// Operands after the sub code.
    pub operands: Vec<(Par, Decoded)>,
}

/// (opcode name, (sub table, sub code), parameter kinds after the sub code)
type Template = (String, Option<(u8, u8)>, Vec<Par>);

/// Parameter kinds of an instruction after its sub code (None = unknown opcode/subcode).
fn template(b: &[u8], pos: usize) -> Option<Template> {
    let def = op_def(b[pos])?;
    match def.subp {
        None => Some((def.name.to_string(), None, def.pars.to_vec())),
        Some(t) => {
            let (sc, _) = decode_operand(b, pos + 1).ok()?;
            let code = sc.const_value()? as u8;
            let sd = sub_def(t, code)?;
            Some((def.name.to_string(), Some((t, code)), sd.pars.to_vec()))
        }
    }
}

/// Decodes one instruction at `pos`.
pub fn decode_instr(b: &[u8], pos: usize) -> Result<Instr, DecodeError> {
    let (name, sub, pars) = template(b, pos).ok_or(DecodeError(pos))?;
    let mut p = pos + 1;
    let mut sub_name = None;
    if let Some((t, code)) = sub {
        let (_, np) = decode_operand(b, p)?;
        p = np;
        sub_name = sub_def(t, code).map(|s| s.name.to_string());
    }
    let mut ops = vec![];
    let mut i = 0;
    while i < pars.len() {
        let par = pars[i];
        match par {
            Par::PNone => {}
            Par::PNo => {
                let (d, np) = decode_operand(b, p)?;
                p = np;
                let n = d.const_value().unwrap_or(0).max(0);
                ops.push((Par::PNo, d));
                for _ in 0..n {
                    let (d, np) = decode_operand(b, p)?;
                    p = np;
                    ops.push((Par::PV, d));
                }
            }
            Par::PValues => {
                let n = ops.last().and_then(|o: &(Par, Decoded)| o.1.const_value()).unwrap_or(0).max(0);
                let kind = pars.get(i + 1).copied().unwrap_or(Par::P8);
                for _ in 0..n {
                    let (d, np) = decode_operand(b, p)?;
                    p = np;
                    ops.push((kind, d));
                }
                i += 1; // the kind after PValues is consumed
            }
            _ => {
                let (d, np) = decode_operand(b, p)?;
                p = np;
                ops.push((par, d));
            }
        }
        i += 1;
    }
    Ok(Instr { pos, len: p - pos, opcode: b[pos], name, sub: sub_name, operands: ops })
}

fn fmt_operand(par: Par, d: &Decoded) -> String {
    match d {
        Decoded::Const(v) if par == Par::PF => {
            let f = f32::from_bits(*v as u32);
            format!("{f}F")
        }
        Decoded::Const(v) => v.to_string(),
        Decoded::Str(s) => format!("'{}'", String::from_utf8_lossy(s)),
        Decoded::Local(v) => format!("LV({v})"),
        Decoded::Global(v) => format!("GV({v})"),
        Decoded::LocalHandle(v) => format!("@LV({v})"),
        Decoded::GlobalHandle(v) => format!("@GV({v})"),
        Decoded::LocalAddr(v) => format!("&LV({v})"),
        Decoded::GlobalAddr(v) => format!("&GV({v})"),
        Decoded::LabelNo(v) => format!("LAB{v}"),
    }
}

impl Instr {
    /// `UI_DRAW(TEXT,1,10,20,'Hi')` style text; jump targets shown as absolute offsets.
    pub fn text(&self) -> String {
        let mut parts: Vec<String> = vec![];
        if let Some(s) = &self.sub {
            parts.push(s.clone());
        }
        let is_jump = self.name.starts_with("JR");
        let n = self.operands.len();
        for (i, (par, d)) in self.operands.iter().enumerate() {
            if is_jump && i == n - 1 {
                if let Decoded::Const(off) = d {
                    parts.push(format!("->{:04X}", (self.pos + self.len) as i64 + *off as i64));
                    continue;
                }
            }
            parts.push(fmt_operand(*par, d));
        }
        format!("{}({})", self.name, parts.join(","))
    }
}

/// Human-readable listing of a whole `.rbf` image.
pub fn disassemble(b: &[u8]) -> Result<String, ImageError> {
    let info = parse_header(b)?;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "// image {} bytes, version {}, {} objects, {} global bytes",
        info.size,
        info.version,
        info.objects.len(),
        info.global_bytes
    );
    let mut starts: Vec<usize> = info.objects.iter().map(|o| o.offset as usize).collect();
    starts.push(b.len());
    for (i, h) in info.objects.iter().enumerate() {
        let kind = if h.is_vmthread() {
            "vmthread".to_string()
        } else if h.is_subcall() {
            "subcall".to_string()
        } else {
            format!("block owner={} triggers={}", h.owner, h.triggers)
        };
        let _ = writeln!(out, "\n// object {} {} locals={} @{:04X}", i + 1, kind, h.local_bytes, h.offset);
        let mut p = h.offset as usize;
        let end = starts.iter().copied().filter(|&s| s > p).min().unwrap_or(b.len());
        if h.is_subcall() && p < b.len() {
            let n = b[p] as usize;
            let mut types = vec![];
            p += 1;
            for _ in 0..n {
                if p >= b.len() {
                    break;
                }
                let t = b[p];
                p += 1;
                if t & 0x07 == 0x04 && p < b.len() {
                    types.push(format!("{t:02X}:{}", b[p]));
                    p += 1;
                } else {
                    types.push(format!("{t:02X}"));
                }
            }
            let _ = writeln!(out, "//   params: {}", types.join(" "));
        }
        while p < end {
            match decode_instr(b, p) {
                Ok(ins) => {
                    let _ = writeln!(out, "  {:04X}  {}", p, ins.text());
                    p += ins.len;
                }
                Err(_) => {
                    let _ = writeln!(out, "  {:04X}  DB 0x{:02X}   // unknown", p, b[p]);
                    p += 1;
                }
            }
        }
    }
    Ok(out)
}
