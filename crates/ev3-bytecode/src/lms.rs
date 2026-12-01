//! A `.lms` assembler that follows LEGO's `assembler.jar` (Logo) rule for rule, so the same
//! source produces a byte-identical `.rbf`. Used for golden tests of our encoder and for
//! hand-written test programs.
//!
//! Supported: `define`, `vmthread`, `subcall`, globals/locals (`DATA8/16/32/F`, `HANDLE`,
//! `DATAS`, `ARRAY8/16/32/F`), parameters (`IN_8 ... IO_S`), labels, instructions with
//! numbers, `1.5F` floats, `'strings'`, enum constants from the bytecode headers, `@handle`,
//! `&address`, `CALL` parameter-count insertion, `define` expressions with `+ - * /`.

use crate::encode::{lc, Code, Operand, StrPrefix};
use crate::image::{Image, Object, ObjectKind};
use crate::opcodes::{enum_value, op_by_name, VM_STR_DEFINES};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LmsError {
    pub line: usize,
    pub msg: String,
}

impl std::fmt::Display for LmsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}
impl std::error::Error for LmsError {}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Word(String),
    Str(Vec<u8>),
}

/// Comment removal + tokenising as in `fileread.logo` (`(`, `)` and `,` are separators).
fn tokenize(src: &str) -> Vec<(usize, Vec<Tok>)> {
    let src = src.replace("\r\n", "\n").replace('\r', "\n");
    let chars: Vec<char> = src.chars().collect();
    let mut lines = vec![];
    let mut cur: Vec<Tok> = vec![];
    let mut word = String::new();
    let mut line = 1usize;
    let mut i = 0;
    let flush = |word: &mut String, cur: &mut Vec<Tok>| {
        if !word.is_empty() {
            cur.push(Tok::Word(std::mem::take(word)));
        }
    };
    while i < chars.len() {
        let c = chars[i];
        match c {
            // `;` starts a comment in Logo's line parser
            ';' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            '/' if chars.get(i + 1) == Some(&'/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            '/' if chars.get(i + 1) == Some(&'*') => {
                i += 2;
                while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                    if chars[i] == '\n' {
                        // keep line numbering
                        flush(&mut word, &mut cur);
                        if !cur.is_empty() {
                            lines.push((line, std::mem::take(&mut cur)));
                        }
                        line += 1;
                    }
                    i += 1;
                }
                i += 2;
                continue;
            }
            '\'' => {
                flush(&mut word, &mut cur);
                let mut s = vec![];
                i += 1;
                while i < chars.len() && chars[i] != '\'' {
                    let ch = chars[i];
                    if ch == '\\' && i + 1 < chars.len() {
                        let n = chars[i + 1];
                        let rep = match n {
                            'r' => Some(13u8),
                            'n' => Some(10),
                            'q' | '\'' => Some(39),
                            't' => Some(9),
                            _ => None,
                        };
                        if let Some(r) = rep {
                            s.push(r);
                            i += 2;
                            continue;
                        }
                    }
                    let mut buf = [0u8; 4];
                    if (ch as u32) < 256 {
                        s.push(ch as u32 as u8);
                    } else {
                        s.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    }
                    i += 1;
                }
                i += 1;
                cur.push(Tok::Str(s));
                continue;
            }
            '(' | ')' | ',' | ' ' | '\t' => flush(&mut word, &mut cur),
            '\n' => {
                flush(&mut word, &mut cur);
                if !cur.is_empty() {
                    lines.push((line, std::mem::take(&mut cur)));
                }
                line += 1;
            }
            _ => word.push(c),
        }
        i += 1;
    }
    flush(&mut word, &mut cur);
    if !cur.is_empty() {
        lines.push((line, cur));
    }
    // `NAME =` continued on the next line is joined (clean-up-whitespace rule)
    let mut out: Vec<(usize, Vec<Tok>)> = vec![];
    for (ln, toks) in lines {
        if let Some(last) = out.last_mut() {
            if matches!(last.1.last(), Some(Tok::Word(w)) if w == "=") {
                last.1.pop();
                last.1.extend(toks);
                continue;
            }
        }
        out.push((ln, toks));
    }
    out
}

fn parse_number(w: &str) -> Option<i64> {
    let (neg, s) = if let Some(r) = w.strip_prefix('-') { (true, r) } else { (false, w) };
    let v = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()?
    } else if let Some(h) = s.strip_prefix('$') {
        i64::from_str_radix(h, 16).ok()?
    } else if s.chars().all(|c| c.is_ascii_digit()) && !s.is_empty() {
        s.parse().ok()?
    } else if let Ok(f) = s.parse::<f64>() {
        if s.contains('.') {
            f.trunc() as i64
        } else {
            return None;
        }
    } else {
        return None;
    };
    Some(if neg { -v } else { v })
}

fn parse_float_f(w: &str) -> Option<f32> {
    let b = w.strip_suffix('F')?;
    if b.is_empty() || !b.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == 'e' || c == 'E') {
        return None;
    }
    b.parse::<f32>().ok()
}

#[derive(Clone, Debug)]
enum Value {
    Num(i64),
    Str(Vec<u8>),
    Sym(String),
}

#[derive(Clone, Debug)]
enum Sym {
    Define(Value),
    Global(u32),
    VmThread(u32),
    SubCall(u32),
}

struct ObjInfo {
    name: String,
    subcall: bool,
    params: usize,
    labels: Vec<String>,
}

fn align(n: u32, a: u32) -> u32 {
    n.div_ceil(a) * a
}

fn size_of_decl(kind: &str, arg: Option<i64>) -> Option<u32> {
    Some(match kind {
        "DATA8" => 1,
        "DATA16" | "HANDLE" => 2,
        "DATA32" | "DATAF" => 4,
        "DATAS" | "ARRAY8" => arg? as u32,
        "ARRAY16" => 2 * arg? as u32,
        "ARRAY32" | "ARRAYF" => 4 * arg? as u32,
        _ => return None,
    })
}

fn param_code(kind: &str) -> Option<u8> {
    Some(match kind {
        "IN_8" => 0x80,
        "IN_16" => 0x81,
        "IN_32" => 0x82,
        "IN_F" => 0x83,
        "IN_S" => 0x84,
        "OUT_8" => 0x40,
        "OUT_16" => 0x41,
        "OUT_32" => 0x42,
        "OUT_F" => 0x43,
        "OUT_S" => 0x44,
        "IO_8" => 0xC0,
        "IO_16" => 0xC1,
        "IO_32" => 0xC2,
        "IO_F" => 0xC3,
        "IO_S" => 0xC4,
        _ => return None,
    })
}

struct Asm {
    syms: HashMap<String, Sym>,
    objects: Vec<ObjInfo>,
    prefix: StrPrefix,
}

impl Asm {
    fn value_of(&self, t: &Tok, line: usize) -> Result<Value, LmsError> {
        match t {
            Tok::Str(s) => Ok(Value::Str(s.clone())),
            Tok::Word(w) => {
                if let Some(n) = parse_number(w) {
                    return Ok(Value::Num(n));
                }
                match self.syms.get(w) {
                    Some(Sym::Define(v)) => Ok(v.clone()),
                    Some(Sym::Global(o)) => Ok(Value::Num(*o as i64)),
                    Some(Sym::VmThread(i)) | Some(Sym::SubCall(i)) => Ok(Value::Num(*i as i64)),
                    None => {
                        if let Some(v) = enum_value(w) {
                            Ok(Value::Num(v as i64))
                        } else if let Some((_, s)) = VM_STR_DEFINES.iter().find(|d| d.0 == w) {
                            Ok(Value::Str(s.as_bytes().to_vec()))
                        } else if parse_float_f(w).is_some() {
                            Ok(Value::Sym(w.clone()))
                        } else {
                            Err(LmsError { line, msg: format!("undefined '{w}'") })
                        }
                    }
                }
            }
        }
    }

    /// `getvalue`: single value or an infix expression with + - * /.
    fn eval(&self, toks: &[Tok], line: usize) -> Result<Value, LmsError> {
        if toks.len() == 1 {
            return self.value_of(&toks[0], line);
        }
        // shunting-yard on integers
        let mut nums: Vec<i64> = vec![];
        let mut ops: Vec<char> = vec![];
        fn prec(c: char) -> u8 {
            if c == '*' || c == '/' {
                2
            } else {
                1
            }
        }
        fn apply(nums: &mut Vec<i64>, op: char) {
            let b = nums.pop().unwrap_or(0);
            let a = nums.pop().unwrap_or(0);
            nums.push(match op {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                _ => {
                    if b == 0 {
                        0
                    } else {
                        a / b
                    }
                }
            });
        }
        for t in toks {
            if let Tok::Word(w) = t {
                if w.len() == 1 && "+-*/".contains(w.as_str()) {
                    let c = w.chars().next().unwrap();
                    while let Some(&top) = ops.last() {
                        if prec(top) >= prec(c) {
                            apply(&mut nums, top);
                            ops.pop();
                        } else {
                            break;
                        }
                    }
                    ops.push(c);
                    continue;
                }
            }
            match self.value_of(t, line)? {
                Value::Num(n) => nums.push(n),
                _ => return Err(LmsError { line, msg: "non-numeric value in expression".into() }),
            }
        }
        while let Some(op) = ops.pop() {
            apply(&mut nums, op);
        }
        Ok(Value::Num(nums.pop().unwrap_or(0)))
    }
}

/// Assembles `.lms` source into an image. `prefix` selects the string-constant prefix
/// (`StrPrefix::Old` reproduces LEGO's assembler).
pub fn assemble(src: &str, prefix: StrPrefix) -> Result<Image, LmsError> {
    let lines = tokenize(src);
    let mut asm = Asm { syms: HashMap::new(), objects: vec![], prefix };
    // ---- pass 0: objects, defines, labels, parameter counts
    let mut cur: Option<usize> = None;
    for (ln, toks) in &lines {
        let first = match &toks[0] {
            Tok::Word(w) => w.as_str(),
            Tok::Str(_) => continue,
        };
        match first {
            "vmthread" | "subcall" => {
                let name = match toks.get(1) {
                    Some(Tok::Word(n)) => n.clone(),
                    _ => return Err(LmsError { line: *ln, msg: "object name expected".into() }),
                };
                asm.objects.push(ObjInfo { name: name.clone(), subcall: first == "subcall", params: 0, labels: vec![] });
                let id = asm.objects.len() as u32;
                asm.syms.insert(name, if first == "subcall" { Sym::SubCall(id) } else { Sym::VmThread(id) });
                cur = Some(asm.objects.len() - 1);
            }
            "define" => {
                let name = match toks.get(1) {
                    Some(Tok::Word(n)) => n.clone(),
                    _ => return Err(LmsError { line: *ln, msg: "define name expected".into() }),
                };
                let v = asm.eval(&toks[2..], *ln)?;
                asm.syms.insert(name, Sym::Define(v));
            }
            w if w.ends_with(':') && toks.len() == 1 => {
                if let Some(c) = cur {
                    asm.objects[c].labels.push(w.trim_end_matches(':').to_string());
                }
            }
            w if param_code(w).is_some() => {
                if let Some(c) = cur {
                    asm.objects[c].params += 1;
                }
            }
            _ => {}
        }
    }
    // ---- pass 1: code
    let mut next_global: u32 = 0;
    let mut objects: Vec<Object> = vec![];
    struct Cur {
        idx: usize,
        code: Code,
        labels: HashMap<String, crate::encode::Label>,
        locals: HashMap<String, u32>,
        next_local: u32,
        params: Vec<u8>,
    }
    let mut cur: Option<Cur> = None;
    for (ln, toks) in &lines {
        let ln = *ln;
        let first = match &toks[0] {
            Tok::Word(w) => w.clone(),
            Tok::Str(_) => return Err(LmsError { line: ln, msg: "line starts with a string".into() }),
        };
        let arg_num = |asm: &Asm, i: usize| -> Result<i64, LmsError> {
            match asm.eval(&toks[i..], ln)? {
                Value::Num(n) => Ok(n),
                _ => Err(LmsError { line: ln, msg: "size expected".into() }),
            }
        };
        match cur.as_mut() {
            None => match first.as_str() {
                "vmthread" | "subcall" => {
                    let name = if let Tok::Word(n) = &toks[1] { n.clone() } else { unreachable!() };
                    let idx = asm.objects.iter().position(|o| o.name == name).unwrap();
                    let mut code = Code::new(asm.prefix);
                    let mut labels = HashMap::new();
                    for l in &asm.objects[idx].labels {
                        labels.insert(l.clone(), code.new_label());
                    }
                    cur = Some(Cur { idx, code, labels, locals: HashMap::new(), next_local: 0, params: vec![] });
                }
                "define" => {}
                k => {
                    let sized = size_of_decl(k, Some(0)).is_some() && toks.len() > 2;
                    let size = size_of_decl(k, if sized { Some(arg_num(&asm, 2)?) } else { None });
                    match (size, toks.get(1)) {
                        (Some(len), Some(Tok::Word(name))) => {
                            if len == 2 {
                                next_global = align(next_global, 2);
                            }
                            if len == 4 {
                                next_global = align(next_global, 4);
                            }
                            asm.syms.insert(name.clone(), Sym::Global(next_global));
                            next_global += len;
                        }
                        _ => return Err(LmsError { line: ln, msg: format!("unexpected '{k}' outside an object") }),
                    }
                }
            },
            Some(c) => {
                if first.ends_with(':') && toks.len() == 1 {
                    let l = c.labels[first.trim_end_matches(':')];
                    c.code.place(l);
                    continue;
                }
                if first == "{" || first == "local" {
                    continue;
                }
                if first == "}" {
                    let c = cur.take().unwrap();
                    let info = &asm.objects[c.idx];
                    let mut code = c.code;
                    if info.subcall {
                        code.emit(crate::opcodes::op::RETURN, &[]);
                    }
                    code.emit(crate::opcodes::op::OBJECT_END, &[]);
                    let bytes = code.finish().map_err(|e| LmsError { line: ln, msg: e.to_string() })?;
                    objects.push(Object {
                        name: info.name.clone(),
                        kind: if info.subcall { ObjectKind::SubCall { params: c.params } } else { ObjectKind::VmThread },
                        local_bytes: c.next_local,
                        code: bytes,
                    });
                    continue;
                }
                let decl = if param_code(&first).is_some() {
                    let len = match &first[first.len() - 1..] {
                        "8" => 1,
                        "6" => 2,
                        "2" | "F" => 4,
                        _ => arg_num(&asm, 2)? as u32,
                    };
                    let pc = param_code(&first).unwrap();
                    c.params.push(pc);
                    if pc & 0x07 == 0x04 {
                        c.params.push(len as u8);
                    }
                    Some(len)
                } else if size_of_decl(&first, Some(0)).is_some() {
                    size_of_decl(&first, if toks.len() > 2 { Some(arg_num(&asm, 2)?) } else { None })
                } else {
                    None
                };
                if let Some(len) = decl {
                    let name = match toks.get(1) {
                        Some(Tok::Word(n)) => n.clone(),
                        _ => return Err(LmsError { line: ln, msg: "variable name expected".into() }),
                    };
                    if len == 2 {
                        c.next_local = align(c.next_local, 2);
                    }
                    if len == 4 {
                        c.next_local = align(c.next_local, 4);
                    }
                    c.locals.insert(name, c.next_local);
                    c.next_local += len;
                    continue;
                }
                // instruction
                let def = op_by_name(&first).ok_or(LmsError { line: ln, msg: format!("unknown opcode '{first}'") })?;
                let mut ops: Vec<Operand> = vec![];
                for (i, t) in toks[1..].iter().enumerate() {
                    ops.push(operand(&asm, c, t, ln)?);
                    if first == "CALL" && i == 0 {
                        if let Tok::Word(n) = t {
                            if let Some(Sym::SubCall(id)) = asm.syms.get(n) {
                                ops.push(Operand::Int(asm.objects[*id as usize - 1].params as i32));
                            }
                        }
                    }
                }
                c.code.emit(def.code, &ops);
            }
        }
        fn operand(asm: &Asm, c: &Cur, t: &Tok, ln: usize) -> Result<Operand, LmsError> {
            match t {
                Tok::Str(s) => Ok(str_operand(s, asm.prefix)),
                Tok::Word(w) => {
                    if let Some(n) = parse_number(w) {
                        return Ok(Operand::Int(n as i32));
                    }
                    if let Some(f) = parse_float_f(w) {
                        return Ok(Operand::Float(f));
                    }
                    if let Some(name) = w.strip_prefix('@') {
                        if let Some(&o) = c.locals.get(name) {
                            return Ok(Operand::LocalHandle(o));
                        }
                        if let Some(Sym::Global(o)) = asm.syms.get(name) {
                            return Ok(Operand::GlobalHandle(*o));
                        }
                        return Err(LmsError { line: ln, msg: format!("undefined '{name}'") });
                    }
                    if let Some(name) = w.strip_prefix('&') {
                        if let Some(&o) = c.locals.get(name) {
                            return Ok(Operand::LocalAddr(o));
                        }
                        if let Some(Sym::Global(o)) = asm.syms.get(name) {
                            return Ok(Operand::GlobalAddr(*o));
                        }
                        return Err(LmsError { line: ln, msg: format!("undefined '{name}'") });
                    }
                    if let Some(&o) = c.locals.get(w) {
                        return Ok(Operand::Local(o));
                    }
                    if let Some(&l) = c.labels.get(w) {
                        return Ok(Operand::Label(l));
                    }
                    match asm.syms.get(w) {
                        Some(Sym::Global(o)) => Ok(Operand::Global(*o)),
                        Some(Sym::VmThread(id)) => Ok(Operand::Raw(vec![*id as u8])),
                        Some(Sym::SubCall(id)) => Ok(Operand::Int(*id as i32)),
                        Some(Sym::Define(v)) => match v {
                            Value::Num(n) => Ok(Operand::Int(*n as i32)),
                            Value::Str(s) => Ok(str_operand(s, asm.prefix)),
                            Value::Sym(s) => operand(asm, c, &Tok::Word(s.clone()), ln),
                        },
                        None => match enum_value(w) {
                            Some(v) => Ok(Operand::Int(v)),
                            None => match VM_STR_DEFINES.iter().find(|d| d.0 == w) {
                                Some((_, s)) => Ok(str_operand(s.as_bytes(), asm.prefix)),
                                None => Err(LmsError { line: ln, msg: format!("undefined '{w}'") }),
                            },
                        },
                    }
                }
            }
        }
    }
    if cur.is_some() {
        return Err(LmsError { line: 0, msg: "missing '}' at end of file".into() });
    }
    Ok(Image::new(next_global, objects))
}

/// LEGO `pass1-str`: a 2-character string starting with `_` is a character constant.
fn str_operand(s: &[u8], prefix: StrPrefix) -> Operand {
    if s.len() == 2 && s[0] == b'_' {
        return Operand::Int(s[1] as i32);
    }
    // Operand::Str needs a String; keep raw bytes exact via Raw.
    let mut v = vec![match prefix {
        StrPrefix::Old => 0x80,
        StrPrefix::Lcs => 0x84,
    }];
    v.extend_from_slice(s);
    v.push(0);
    let _ = lc; // (keep import used in all cfgs)
    Operand::Raw(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tiny_program_matches_lego_assembler() {
        // Same source as the first manual run of assembler.jar (bytes copied from its output).
        let src = "// test\nvmthread  MAIN\n{\n  DATA8   Tmp\n  DATA32  Big\n  MOVE8_8(5,Tmp)\n  MOVE32_32(100000,Big)\nLoop:\n  ADD8(Tmp,1,Tmp)\n  JR(Loop)\n}\n";
        let img = assemble(src, StrPrefix::Old).unwrap();
        let expected: Vec<u8> = vec![
            0x4c, 0x45, 0x47, 0x4f, 0x2f, 0x00, 0x00, 0x00, 0x68, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1c, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x30, 0x05, 0x40, 0x3a, 0x83, 0xa0, 0x86, 0x01,
            0x00, 0x44, 0x10, 0x40, 0x01, 0x40, 0x40, 0x82, 0xf8, 0xff, 0x0a,
        ];
        assert_eq!(img.to_bytes(), expected);
    }
}
