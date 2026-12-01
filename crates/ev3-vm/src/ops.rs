//! Opcode implementations. Each arm follows the firmware function named in its comment
//! (lms2012.c, c_math.c, c_move.c, c_branch.c, c_compare.c, c_timer.c, c_memory.c, c_ui.c,
//! c_output.c, c_input.c).

use crate::cfmt::{self, Arg};
use crate::devices::{PS_PER_MS, UI_TICK_MS};
use crate::font::NORMAL_FONT;
use crate::vm::{fault, Array, Dispatch, Loc, ObjStatus, Region, Vm, MAX_ARRAY_BYTES, MAX_DEVICE_BUSY_PS, MAX_HANDLES, PRG_PRIORITY, R};
use crate::{SensorKind, SoundEvent, SoundEventKind, TextEvent};
use ev3_bytecode::opcodes::{op_def, sub_def};
use ev3_bytecode::{op, sub};

const DATA8_NAN: i8 = -128;
const DATA16_NAN: i16 = -32768;
const DATA32_NAN: i32 = i32::MIN;
const DATAF_NAN: f32 = f32::from_bits(0x7FC0_0000);
const MAX_ARRAY_SIZE: i64 = 1_000_000_000;
const DESCR_SIZE: i64 = 12;

fn unsupported<T>(opc: u8, subcode: Option<i8>) -> R<T> {
    let def = op_def(opc);
    let name = def.map(|d| d.name).unwrap_or("?");
    match (def, subcode) {
        (None, _) => fault(format!("unknown opcode 0x{opc:02X}")),
        (Some(d), Some(sc)) => {
            let sname = d.subp.and_then(|t| sub_def(t, sc as u8)).map(|s| s.name.to_string()).unwrap_or_else(|| format!("sub code {sc}"));
            fault(format!("{name}({sname}) is not supported by the simulator"))
        }
        (Some(_), None) => fault(format!("opcode {name} is not supported by the simulator")),
    }
}

fn jump(vm: &mut Vm, off: i32) -> R<()> {
    let n = vm.ip as i64 + off as i64;
    if n < 0 || n > vm.image.len() as i64 {
        return fault(format!("jump target {n} outside the image"));
    }
    vm.ip = n as usize;
    Ok(())
}

/// 1-based object id from an operand to a 0-based index (no range check in the firmware for
/// OBJECT_TRIG / OBJECT_WAIT / CALL – an invalid id would crash it).
fn obj_index(vm: &Vm, id: i16) -> R<usize> {
    let id = id as u16 as usize;
    if id == 0 || id > vm.objs.len() {
        return fault(format!("object id {id} does not exist"));
    }
    Ok(id - 1)
}

fn shl(v: i32, n: i32) -> i32 {
    let s = (n as u32) & 0xFF;
    if s >= 32 {
        0
    } else {
        v.wrapping_shl(s)
    }
}

/// `(DATAx)Tmp` after the clamping in c_move.c (C truncation toward zero).
fn f_to_i(v: f32, min: f32, max: f32) -> i32 {
    let mut t = v;
    if t > max {
        t = max;
    }
    if t < min {
        t = min;
    }
    t as i32
}

macro_rules! bin {
    ($vm:ident, $rd:ident, $wr:ident, |$a:ident, $b:ident| $e:expr) => {{
        let $a = $vm.$rd()?;
        let $b = $vm.$rd()?;
        $vm.$wr($e)?;
    }};
}

macro_rules! cmp {
    ($vm:ident, $rd:ident, |$a:ident, $b:ident| $e:expr) => {{
        let $a = $vm.$rd()?;
        let $b = $vm.$rd()?;
        $vm.wr8(if $e { 1 } else { 0 })?;
    }};
}

macro_rules! jr {
    ($vm:ident, $rd:ident, |$a:ident, $b:ident| $e:expr) => {{
        let $a = $vm.$rd()?;
        let $b = $vm.$rd()?;
        if $e {
            let off = $vm.rd32()?;
            jump($vm, off)?;
        } else {
            $vm.advance()?;
        }
    }};
}

macro_rules! select {
    ($vm:ident, $rd:ident, $wr:ident) => {{
        let flag = $vm.rd8()?;
        let a = $vm.$rd()?;
        let b = $vm.$rd()?;
        $vm.$wr(if flag != 0 { a } else { b })?;
    }};
}

/// Executes the instruction at `vm.ip`.
pub(crate) fn exec(vm: &mut Vm) -> R<()> {
    let pos = vm.ip;
    let opc = vm.fetch()?;
    match opc {
        // ------------------------------------------------------------------ VM (lms2012.c)
        op::ERROR => return fault("opcode ERROR executed (firmware: INSTR break, program stops)"),
        op::NOP => {}
        op::PROGRAM_STOP => {
            // ProgramStop: GUI_SLOT (0) stops all programs, CURRENT_SLOT (-1) / USER_SLOT (1) this one
            let prg = vm.rd16()?;
            if prg == 0 || prg == -1 || prg == 1 {
                vm.set_dispatch(Dispatch::PrgEnd);
            }
        }
        op::OBJECT_STOP => {
            // ObjectDeQueue
            let id = vm.rd16()? as u16 as usize;
            if id >= 1 && id <= vm.objs.len() {
                vm.objs[id - 1].ip = vm.ip;
                vm.objs[id - 1].status = ObjStatus::Stopped;
                vm.set_dispatch(Dispatch::StopBreak);
            }
        }
        op::OBJECT_START => {
            let id = vm.rd16()? as u16 as usize;
            enqueue(vm, id);
        }
        op::OBJECT_TRIG => {
            let id = vm.rd16()?;
            let i = obj_index(vm, id)?;
            vm.objs[i].status = ObjStatus::Waiting;
            if vm.objs[i].u != 0 {
                vm.objs[i].u -= 1;
                if vm.objs[i].u == 0 {
                    enqueue(vm, i + 1);
                }
            }
        }
        op::OBJECT_WAIT => {
            let id = vm.rd16()?;
            let i = obj_index(vm, id)?;
            if vm.objs[i].status != ObjStatus::Stopped {
                vm.busy(pos, None);
            }
        }
        op::RETURN => object_return(vm)?,
        op::CALL => object_call(vm, pos)?,
        op::OBJECT_END => {
            let c = vm.cur;
            vm.objs[c].ip = vm.objs[c].offset;
            vm.objs[c].status = ObjStatus::Stopped;
            vm.set_dispatch(Dispatch::StopBreak);
        }
        op::SLEEP => vm.set_dispatch(Dispatch::SleepBreak),
        op::PROGRAM_INFO => program_info(vm)?,
        op::LABEL => {
            vm.par()?;
        }
        op::PROBE => {
            for _ in 0..4 {
                vm.par()?;
            }
        }
        op::RANDOM => {
            // Random
            let min = vm.rd16()?;
            let max = vm.rd16()?;
            let mut r = vm.rng.next() as i16;
            if r < 0 {
                r = 0i16.wrapping_sub(r);
            }
            let r = (((r as i32) * (max as i32 - min as i32) + 16383) / 32767) as i16;
            vm.wr16(r.wrapping_add(min))?;
        }
        op::INFO => info(vm, opc)?,
        op::STRINGS => strings(vm, opc)?,
        op::PORT_CNV_OUTPUT => {
            let mut p = vm.rd32()?;
            let bit = |d: i32| -> i8 { shl(1, d - 1) as i8 };
            let second = bit(p % 10);
            p /= 10;
            let first = bit(p % 10);
            p /= 10;
            let mut layer = ((p % 10) as i8).wrapping_sub(1);
            if layer < 0 {
                layer = 0;
            }
            vm.wr8(layer)?;
            vm.wr8(first | second)?;
            vm.wr8((first > second) as i8)?;
        }
        op::PORT_CNV_INPUT => {
            let mut p = vm.rd32()?;
            let port = ((p % 10) as i8).wrapping_sub(1);
            p /= 100;
            let mut layer = ((p % 10) as i8).wrapping_sub(1);
            if layer < 0 {
                layer = 0;
            }
            vm.wr8(layer)?;
            vm.wr8(port)?;
        }
        op::NOTE_TO_FREQ => {
            const NOTES: [(&str, i16); 36] = [
                ("C4", 262), ("D4", 294), ("E4", 330), ("F4", 349), ("G4", 392), ("A4", 440), ("B4", 494),
                ("C5", 523), ("D5", 587), ("E5", 659), ("F5", 698), ("G5", 784), ("A5", 880), ("B5", 988),
                ("C6", 1047), ("D6", 1175), ("E6", 1319), ("F6", 1397), ("G6", 1568), ("A6", 1760), ("B6", 1976),
                ("C#4", 277), ("D#4", 311), ("F#4", 370), ("G#4", 415), ("A#4", 466), ("C#5", 554), ("D#5", 622),
                ("F#5", 740), ("G#5", 831), ("A#5", 932), ("C#6", 1109), ("D#6", 1245), ("F#6", 1480), ("G#6", 1661),
                ("A#6", 1865),
            ];
            let l = vm.par()?;
            let s = vm.cstr(l);
            let f = NOTES.iter().find(|n| n.0.as_bytes() == s.as_slice()).map(|n| n.1).unwrap_or(440);
            vm.wr16(f)?;
        }

        // ------------------------------------------------------------------- c_math.c
        op::ADD8 => bin!(vm, rd8, wr8, |a, b| a.wrapping_add(b)),
        op::ADD16 => bin!(vm, rd16, wr16, |a, b| a.wrapping_add(b)),
        op::ADD32 => bin!(vm, rd32, wr32, |a, b| a.wrapping_add(b)),
        op::ADDF => bin!(vm, rdf, wrf, |a, b| a + b),
        op::SUB8 => bin!(vm, rd8, wr8, |a, b| a.wrapping_sub(b)),
        op::SUB16 => bin!(vm, rd16, wr16, |a, b| a.wrapping_sub(b)),
        op::SUB32 => bin!(vm, rd32, wr32, |a, b| a.wrapping_sub(b)),
        op::SUBF => bin!(vm, rdf, wrf, |a, b| a - b),
        op::MUL8 => bin!(vm, rd8, wr8, |a, b| a.wrapping_mul(b)),
        op::MUL16 => bin!(vm, rd16, wr16, |a, b| a.wrapping_mul(b)),
        op::MUL32 => bin!(vm, rd32, wr32, |a, b| a.wrapping_mul(b)),
        op::MULF => bin!(vm, rdf, wrf, |a, b| a * b),
        // cMathDiv8/16/32: x/0 -> MAX for x>0, MIN for x<0, 0 for 0
        op::DIV8 => bin!(vm, rd8, wr8, |a, b| if b == 0 { a.signum() * 127 } else { a.wrapping_div(b) }),
        op::DIV16 => bin!(vm, rd16, wr16, |a, b| if b == 0 { a.signum() * 32767 } else { a.wrapping_div(b) }),
        op::DIV32 => bin!(vm, rd32, wr32, |a, b| if b == 0 { a.signum() * i32::MAX } else { a.wrapping_div(b) }),
        op::DIVF => bin!(vm, rdf, wrf, |a, b| a / b),
        op::OR8 => bin!(vm, rd8, wr8, |a, b| a | b),
        op::OR16 => bin!(vm, rd16, wr16, |a, b| a | b),
        op::OR32 => bin!(vm, rd32, wr32, |a, b| a | b),
        op::AND8 => bin!(vm, rd8, wr8, |a, b| a & b),
        op::AND16 => bin!(vm, rd16, wr16, |a, b| a & b),
        op::AND32 => bin!(vm, rd32, wr32, |a, b| a & b),
        op::XOR8 => bin!(vm, rd8, wr8, |a, b| a ^ b),
        op::XOR16 => bin!(vm, rd16, wr16, |a, b| a ^ b),
        op::XOR32 => bin!(vm, rd32, wr32, |a, b| a ^ b),
        op::RL8 => bin!(vm, rd8, wr8, |a, b| shl(a as i32, b as i32) as i8),
        op::RL16 => bin!(vm, rd16, wr16, |a, b| shl(a as i32, b as i32) as i16),
        op::RL32 => bin!(vm, rd32, wr32, |a, b| shl(a, b)),
        op::MATH => math(vm, opc)?,

        // ------------------------------------------------------------------- c_move.c
        op::INIT_BYTES => {
            let dest = vm.par()?;
            let len = vm.rd32()?;
            let mut i = 0i64;
            while i < len as i64 {
                let v = vm.rd8()?;
                let l = vm.loc_add(dest, i)?;
                vm.st8(l, v)?;
                i += 1;
            }
        }
        op::MOVE8_8 => {
            let v = vm.rd8()?;
            vm.wr8(v)?;
        }
        op::MOVE8_16 => {
            let v = vm.rd8()?;
            vm.wr16(if v == DATA8_NAN { DATA16_NAN } else { v as i16 })?;
        }
        op::MOVE8_32 => {
            let v = vm.rd8()?;
            vm.wr32(if v == DATA8_NAN { DATA32_NAN } else { v as i32 })?;
        }
        op::MOVE8_F => {
            let v = vm.rd8()?;
            vm.wrf(if v == DATA8_NAN { DATAF_NAN } else { v as f32 })?;
        }
        op::MOVE16_8 => {
            let v = vm.rd16()?;
            vm.wr8(if v == DATA16_NAN { DATA8_NAN } else { v.clamp(-127, 127) as i8 })?;
        }
        op::MOVE16_16 => {
            let v = vm.rd16()?;
            vm.wr16(v)?;
        }
        op::MOVE16_32 => {
            let v = vm.rd16()?;
            vm.wr32(if v == DATA16_NAN { DATA32_NAN } else { v as i32 })?;
        }
        op::MOVE16_F => {
            let v = vm.rd16()?;
            vm.wrf(if v == DATA16_NAN { DATAF_NAN } else { v as f32 })?;
        }
        op::MOVE32_8 => {
            let v = vm.rd32()?;
            vm.wr8(if v == DATA32_NAN { DATA8_NAN } else { v.clamp(-127, 127) as i8 })?;
        }
        op::MOVE32_16 => {
            let v = vm.rd32()?;
            vm.wr16(if v == DATA32_NAN { DATA16_NAN } else { v.clamp(-32767, 32767) as i16 })?;
        }
        op::MOVE32_32 => {
            let v = vm.rd32()?;
            vm.wr32(v)?;
        }
        op::MOVE32_F => {
            let v = vm.rd32()?;
            vm.wrf(if v == DATA32_NAN { DATAF_NAN } else { v as f32 })?;
        }
        op::MOVEF_8 => {
            let v = vm.rdf()?;
            vm.wr8(if v.is_nan() { DATA8_NAN } else { f_to_i(v, -127.0, 127.0) as i8 })?;
        }
        op::MOVEF_16 => {
            let v = vm.rdf()?;
            vm.wr16(if v.is_nan() { DATA16_NAN } else { f_to_i(v, -32767.0, 32767.0) as i16 })?;
        }
        op::MOVEF_32 => {
            let v = vm.rdf()?;
            vm.wr32(if v.is_nan() { DATA32_NAN } else { f_to_i(v, -2147483647.0, 2147483647.0) })?;
        }
        op::MOVEF_F => {
            let v = vm.rdf()?;
            vm.wrf(v)?;
        }
        op::READ8 | op::READ16 | op::READ32 | op::READF => {
            // cMoveRead8..F: DEST = SOURCE[INDEX] (INDEX is DATA8)
            let src = vm.par()?;
            let idx = vm.rd8()? as i64;
            let size = match opc {
                op::READ8 => 1,
                op::READ16 => 2,
                _ => 4,
            };
            let l = vm.loc_add(src, idx * size)?;
            match opc {
                op::READ8 => {
                    let v = vm.ld8(l)?;
                    vm.wr8(v)?;
                }
                op::READ16 => {
                    let v = vm.ld16(l)?;
                    vm.wr16(v)?;
                }
                _ => {
                    let v = vm.ld32(l)?;
                    vm.wr32(v)?;
                }
            }
        }
        op::WRITE8 | op::WRITE16 | op::WRITE32 | op::WRITEF => {
            // cMoveWrite8..F: DEST[INDEX] = VALUE
            let size = match opc {
                op::WRITE8 => 1,
                op::WRITE16 => 2,
                _ => 4,
            };
            let v = vm.par()?;
            let bytes: Vec<u8> = match size {
                1 => vec![vm.ld8(v)? as u8],
                2 => vm.ld16(v)?.to_le_bytes().to_vec(),
                _ => vm.ld32(v)?.to_le_bytes().to_vec(),
            };
            let idx = vm.rd8()? as i64;
            let dest = vm.par()?;
            let l = vm.loc_add(dest, idx * size)?;
            vm.wr_bytes(l, &bytes)?;
        }

        // ----------------------------------------------------------------- c_branch.c
        op::JR => {
            let off = vm.rd32()?;
            jump(vm, off)?;
        }
        op::JR_FALSE => {
            if vm.rd8()? == 0 {
                let off = vm.rd32()?;
                jump(vm, off)?;
            } else {
                vm.advance()?;
            }
        }
        op::JR_TRUE => {
            if vm.rd8()? != 0 {
                let off = vm.rd32()?;
                jump(vm, off)?;
            } else {
                vm.advance()?;
            }
        }
        op::JR_NAN => {
            if vm.rdf()?.is_nan() {
                let off = vm.rd32()?;
                jump(vm, off)?;
            } else {
                vm.advance()?;
            }
        }
        op::JR_LT8 => jr!(vm, rd8, |a, b| a < b),
        op::JR_LT16 => jr!(vm, rd16, |a, b| a < b),
        op::JR_LT32 => jr!(vm, rd32, |a, b| a < b),
        op::JR_LTF => jr!(vm, rdf, |a, b| a < b),
        op::JR_GT8 => jr!(vm, rd8, |a, b| a > b),
        op::JR_GT16 => jr!(vm, rd16, |a, b| a > b),
        op::JR_GT32 => jr!(vm, rd32, |a, b| a > b),
        op::JR_GTF => jr!(vm, rdf, |a, b| a > b),
        op::JR_EQ8 => jr!(vm, rd8, |a, b| a == b),
        op::JR_EQ16 => jr!(vm, rd16, |a, b| a == b),
        op::JR_EQ32 => jr!(vm, rd32, |a, b| a == b),
        op::JR_EQF => jr!(vm, rdf, |a, b| a == b),
        op::JR_NEQ8 => jr!(vm, rd8, |a, b| a != b),
        op::JR_NEQ16 => jr!(vm, rd16, |a, b| a != b),
        op::JR_NEQ32 => jr!(vm, rd32, |a, b| a != b),
        op::JR_NEQF => jr!(vm, rdf, |a, b| a != b),
        op::JR_LTEQ8 => jr!(vm, rd8, |a, b| a <= b),
        op::JR_LTEQ16 => jr!(vm, rd16, |a, b| a <= b),
        op::JR_LTEQ32 => jr!(vm, rd32, |a, b| a <= b),
        op::JR_LTEQF => jr!(vm, rdf, |a, b| a <= b),
        op::JR_GTEQ8 => jr!(vm, rd8, |a, b| a >= b),
        op::JR_GTEQ16 => jr!(vm, rd16, |a, b| a >= b),
        op::JR_GTEQ32 => jr!(vm, rd32, |a, b| a >= b),
        op::JR_GTEQF => jr!(vm, rdf, |a, b| a >= b),

        // ---------------------------------------------------------------- c_compare.c
        op::CP_LT8 => cmp!(vm, rd8, |a, b| a < b),
        op::CP_LT16 => cmp!(vm, rd16, |a, b| a < b),
        op::CP_LT32 => cmp!(vm, rd32, |a, b| a < b),
        op::CP_LTF => cmp!(vm, rdf, |a, b| a < b),
        op::CP_GT8 => cmp!(vm, rd8, |a, b| a > b),
        op::CP_GT16 => cmp!(vm, rd16, |a, b| a > b),
        op::CP_GT32 => cmp!(vm, rd32, |a, b| a > b),
        op::CP_GTF => cmp!(vm, rdf, |a, b| a > b),
        op::CP_EQ8 => cmp!(vm, rd8, |a, b| a == b),
        op::CP_EQ16 => cmp!(vm, rd16, |a, b| a == b),
        op::CP_EQ32 => cmp!(vm, rd32, |a, b| a == b),
        op::CP_EQF => cmp!(vm, rdf, |a, b| a == b),
        op::CP_NEQ8 => cmp!(vm, rd8, |a, b| a != b),
        op::CP_NEQ16 => cmp!(vm, rd16, |a, b| a != b),
        op::CP_NEQ32 => cmp!(vm, rd32, |a, b| a != b),
        op::CP_NEQF => cmp!(vm, rdf, |a, b| a != b),
        op::CP_LTEQ8 => cmp!(vm, rd8, |a, b| a <= b),
        op::CP_LTEQ16 => cmp!(vm, rd16, |a, b| a <= b),
        op::CP_LTEQ32 => cmp!(vm, rd32, |a, b| a <= b),
        op::CP_LTEQF => cmp!(vm, rdf, |a, b| a <= b),
        op::CP_GTEQ8 => cmp!(vm, rd8, |a, b| a >= b),
        op::CP_GTEQ16 => cmp!(vm, rd16, |a, b| a >= b),
        op::CP_GTEQ32 => cmp!(vm, rd32, |a, b| a >= b),
        op::CP_GTEQF => cmp!(vm, rdf, |a, b| a >= b),
        op::SELECT8 => select!(vm, rd8, wr8),
        op::SELECT16 => select!(vm, rd16, wr16),
        op::SELECT32 => select!(vm, rd32, wr32),
        op::SELECTF => select!(vm, rdf, wrf),

        // ------------------------------------------------------------------ c_timer.c
        op::TIMER_WAIT => {
            let t = vm.rd32()? as u32;
            let v = vm.wall_ms().wrapping_add(t);
            vm.wr32(v as i32)?;
        }
        op::TIMER_READY => {
            let t = vm.rd32()? as u32;
            if t > vm.wall_ms() {
                let wake = vm.ps_at_wall_ms(t);
                vm.busy(pos, Some(wake));
            }
        }
        op::TIMER_READ => {
            let start = (vm.cfg.clock_base_us / 1000) as u32;
            let v = vm.wall_ms().wrapping_sub(start);
            vm.wr32(v as i32)?;
        }
        op::TIMER_READ_US => {
            let v = vm.wall_us() as u32;
            vm.wr32(v as i32)?;
        }

        // --------------------------------------------------------------------- c_ui.c
        op::UI_FLUSH => {}
        op::UI_READ => ui_read(vm, opc)?,
        op::UI_WRITE => ui_write(vm, opc)?,
        op::UI_BUTTON => ui_button(vm, opc, pos)?,
        op::UI_DRAW => ui_draw(vm, opc)?,
        op::KEEP_ALIVE => {
            let m = vm.sleep_minutes;
            vm.wr8(m)?;
        }

        // ------------------------------------------------------------------ c_memory.c
        op::ARRAY => array(vm, opc, pos)?,
        op::ARRAY_WRITE => {
            // cMemoryArrayWrite
            let h = vm.rd16()? as i32;
            let index = vm.rd32()?;
            let pv = vm.par()?;
            let mut ok = false;
            if vm.array(h).is_some() && index >= 0 {
                let need = index as i64 + 1;
                let elems = vm.array(h).map(|a| a.elems as i64).unwrap_or(0);
                ok = need <= elems || resize(vm, h, need as i32).is_some();
                if ok {
                    write_elem(vm, h, index, pv)?;
                }
            }
            if !ok {
                vm.set_dispatch(Dispatch::Fail(format!("ARRAY_WRITE to handle {h} index {index} failed")));
            }
        }
        op::ARRAY_READ => {
            // cMemoryArrayRead: out of range -> FAIL break (the program stops)
            let h = vm.rd16()? as i32;
            let index = vm.rd32()?;
            let elems = vm.array(h).map(|a| a.elems);
            match elems {
                Some(n) if index >= 0 && index < n => {
                    let (ty, off) = {
                        let a = vm.array(h).unwrap_or_else(|| unreachable!());
                        (a.ty, index as u32 * a.esize)
                    };
                    let src = Loc::Mem(Region::Arr(h as u16), off);
                    match ty {
                        0 => {
                            let v = vm.ld8(src)?;
                            vm.wr8(v)?;
                        }
                        1 => {
                            let v = vm.ld16(src)?;
                            vm.wr16(v)?;
                        }
                        _ => {
                            let v = vm.ld32(src)?;
                            vm.wr32(v)?;
                        }
                    }
                }
                _ => {
                    vm.advance()?;
                    vm.set_dispatch(Dispatch::Fail(format!("ARRAY_READ of handle {h} index {index} out of range")));
                }
            }
        }
        op::ARRAY_APPEND => {
            let h = vm.rd16()? as i32;
            let pv = vm.par()?;
            let mut ok = false;
            if let Some(n) = vm.array(h).map(|a| a.elems) {
                if resize(vm, h, n.wrapping_add(1)).is_some() {
                    write_elem(vm, h, n, pv)?;
                    ok = true;
                }
            }
            if !ok {
                vm.set_dispatch(Dispatch::Fail(format!("ARRAY_APPEND to handle {h} failed")));
            }
        }
        op::MEMORY_USAGE => {
            vm.wr32(6000)?;
            let f = vm.cfg.memory_free_kb as i32;
            vm.wr32(f)?;
        }

        // ------------------------------------------------------------------- sound
        op::SOUND => sound(vm, opc)?,
        op::SOUND_TEST => {
            let b = vm.sound.busy(vm.now) as i8;
            vm.wr8(b)?;
        }
        op::SOUND_READY => {
            if vm.sound.busy(vm.now) {
                let wake = vm.sound.until.filter(|&t| t != u64::MAX);
                vm.busy(pos, wake);
            }
        }

        // ----------------------------------------------------------------- c_input.c
        op::INPUT_DEVICE_LIST => {
            let len = vm.rd8()?;
            let list = vm.par()?;
            let changed = vm.par()?;
            for i in 0..(len.max(0) as i64).min(32) {
                let t = device_type(vm, i as i8);
                let l = vm.loc_add(list, i)?;
                vm.st8(l, t)?;
            }
            vm.st8(changed, 0)?;
        }
        op::INPUT_DEVICE => input_device(vm, opc, pos)?,
        op::INPUT_READ | op::INPUT_READSI => {
            // cInputRead / cInputReadSi: set type/mode, read data set 0 (no blocking)
            let dev = input_dev(vm)?;
            let _ty = vm.rd8()?;
            let mode = vm.rd8()?;
            set_mode(vm, dev, mode);
            let v = read_si(vm, dev, mode);
            if opc == op::INPUT_READ {
                let p = to_pct(vm, dev, v);
                vm.wr8(p)?;
            } else {
                vm.wrf(v)?;
            }
        }
        op::INPUT_TEST => {
            let dev = input_dev(vm)?;
            let b = match dev {
                Dev::Sensor(i) => vm.sensors[i].dev_busy(vm.now),
                Dev::Motor(_) => false,
                Dev::None => true,
            };
            vm.wr8(b as i8)?;
        }
        op::INPUT_READY => {
            let dev = input_dev(vm)?;
            if let Dev::Sensor(i) = dev {
                if vm.sensors[i].dev_busy(vm.now) {
                    let w = vm.sensors[i].busy_until;
                    vm.busy(pos, Some(w));
                }
            }
        }
        op::INPUT_WRITE => {
            for _ in 0..4 {
                vm.par()?;
            }
        }

        // ---------------------------------------------------------------- c_output.c
        op::OUTPUT_SET_TYPE => {
            out_layer(vm)?;
            vm.par()?;
            vm.par()?;
        }
        op::OUTPUT_RESET => {
            out_layer(vm)?;
            let nos = vm.rd8()?;
            vm.motors.reset(nos);
        }
        op::OUTPUT_STOP => {
            out_layer(vm)?;
            let nos = vm.rd8()?;
            let brake = vm.rd8()?;
            vm.motors.stop(nos, brake != 0);
        }
        op::OUTPUT_SPEED => {
            out_layer(vm)?;
            let nos = vm.rd8()?;
            let v = vm.rd8()?;
            vm.motors.speed(nos, v);
        }
        op::OUTPUT_POWER => {
            out_layer(vm)?;
            let nos = vm.rd8()?;
            let v = vm.rd8()?;
            vm.motors.power(nos, v);
        }
        op::OUTPUT_START => {
            out_layer(vm)?;
            let nos = vm.rd8()?;
            let owner = (vm.cur + 1) as u16;
            vm.motors.start(nos, owner);
        }
        op::OUTPUT_POLARITY => {
            out_layer(vm)?;
            let nos = vm.rd8()?;
            let p = vm.rd8()?;
            vm.motors.polarity(nos, p);
        }
        op::OUTPUT_READ => {
            let layer = vm.rd8()?;
            let no = vm.rd8()?;
            vm.motors.sync(vm.now);
            let (s, t) = match (layer, vm.motors.m.get(no as usize)) {
                (0, Some(m)) if no >= 0 => (m.speed_pct(), m.tacho_counts()),
                _ => (0, 0),
            };
            vm.wr8(s)?;
            vm.wr32(t)?;
        }
        op::OUTPUT_READY => {
            let layer = vm.rd8()?;
            let nos = vm.rd8()?;
            vm.motors.sync(vm.now);
            let owner = (vm.cur + 1) as u16;
            if layer == 0 && vm.motors.ready_busy(nos, owner) {
                let w = vm.motors.next_step_ps(vm.now);
                vm.busy(pos, Some(w));
            }
        }
        op::OUTPUT_TEST => {
            let layer = vm.rd8()?;
            let nos = vm.rd8()?;
            vm.motors.sync(vm.now);
            let b = layer != 0 || vm.motors.test_busy(nos);
            vm.wr8(b as i8)?;
        }
        op::OUTPUT_STEP_POWER | op::OUTPUT_TIME_POWER | op::OUTPUT_STEP_SPEED | op::OUTPUT_TIME_SPEED => {
            out_layer(vm)?;
            let nos = vm.rd8()?;
            let v = vm.rd8()?;
            let a = vm.rd32()?;
            let b = vm.rd32()?;
            let c = vm.rd32()?;
            let brake = vm.rd8()?;
            let regulated = matches!(opc, op::OUTPUT_STEP_SPEED | op::OUTPUT_TIME_SPEED);
            let time = matches!(opc, op::OUTPUT_TIME_POWER | op::OUTPUT_TIME_SPEED);
            let owner = (vm.cur + 1) as u16;
            vm.motors.sync(vm.now);
            vm.motors.profile(nos, regulated, v, a, b, c, time, brake != 0, owner);
        }
        op::OUTPUT_STEP_SYNC | op::OUTPUT_TIME_SYNC => {
            out_layer(vm)?;
            let nos = vm.rd8()?;
            let speed = vm.rd8()?;
            let turn = vm.rd16()?;
            let amount = vm.rd32()?;
            let brake = vm.rd8()?;
            let owner = (vm.cur + 1) as u16;
            vm.motors.sync(vm.now);
            vm.motors.sync_cmd(nos, speed, turn, amount, opc == op::OUTPUT_TIME_SYNC, brake != 0, owner);
        }
        op::OUTPUT_CLR_COUNT => {
            out_layer(vm)?;
            let nos = vm.rd8()?;
            vm.motors.sync(vm.now);
            vm.motors.clr_count(nos);
        }
        op::OUTPUT_GET_COUNT => {
            let layer = vm.rd8()?;
            let no = vm.rd8()?;
            vm.motors.sync(vm.now);
            let t = match (layer, vm.motors.m.get(no as usize)) {
                (0, Some(m)) if no >= 0 => m.tacho_sensor(),
                _ => 0,
            };
            vm.wr32(t)?;
        }
        op::OUTPUT_PRG_STOP => {
            vm.motors.sync(vm.now);
            vm.motors.prg_stop();
        }
        _ => return unsupported(opc, None),
    }
    Ok(())
}

/// ObjectEnQueue (range checked)
fn enqueue(vm: &mut Vm, id: usize) {
    if id >= 1 && id <= vm.objs.len() {
        let o = &mut vm.objs[id - 1];
        o.status = ObjStatus::Running;
        o.ip = o.offset;
        o.u = o.triggers;
    }
}

fn image_byte(vm: &Vm, i: usize) -> R<u8> {
    match vm.image.get(i) {
        Some(&b) => Ok(b),
        None => fault("subcall parameter list outside the image"),
    }
}

fn byte_or_zero(vm: &Vm, l: Loc, k: i64) -> u8 {
    vm.loc_add(l, k).and_then(|l| vm.rd_bytes::<1>(l)).map(|b| b[0]).unwrap_or(0)
}

/// ObjectCall + CopyParsToLocals
fn object_call(vm: &mut Vm, pos: usize) -> R<()> {
    let id = vm.rd16()?;
    let callee = obj_index(vm, id)?;
    if vm.objs[callee].status != ObjStatus::Stopped {
        // object locked - rewind IP; DISABLE_NEW_CALL_MUTEX is not defined -> Blocked = 1
        vm.objs[callee].blocked = true;
        vm.busy(pos, None);
        return Ok(());
    }
    vm.par()?; // number of parameters
    let off = vm.objs[callee].offset;
    vm.objs[callee].ip = off;
    vm.objs[callee].u = (vm.cur + 1) as u16; // CallerId
    // CopyParsToLocals
    let tmp_ip = vm.ip;
    let mut tip = off;
    let dst = vm.objs[callee].local_idx as u16;
    let n = image_byte(vm, tip)?;
    tip += 1;
    let mut lp: i64 = 0;
    for _ in 0..n {
        let ty = image_byte(vm, tip)?;
        tip += 1;
        let res = vm.par()?;
        let dl = |lp: i64| Loc::Mem(Region::Loc(dst), lp as u32);
        if ty & 0x80 != 0 {
            match ty & 0x07 {
                0 => {
                    let b = vm.rd_bytes::<1>(res)?;
                    vm.wr_bytes(dl(lp), &b)?;
                    lp += 1;
                }
                1 => {
                    lp = (lp + 1) & !1;
                    let b = vm.rd_bytes::<2>(res)?;
                    vm.wr_bytes(dl(lp), &b)?;
                    lp += 2;
                }
                2 | 3 => {
                    lp = (lp + 3) & !3;
                    let b = vm.rd_bytes::<4>(res)?;
                    vm.wr_bytes(dl(lp), &b)?;
                    lp += 4;
                }
                4 => {
                    let size = image_byte(vm, tip)? as i64;
                    tip += 1;
                    let mut flag = 1u8;
                    for k in 0..size {
                        if flag != 0 {
                            flag = byte_or_zero(vm, res, k);
                        }
                        vm.wr_bytes(dl(lp), &[flag])?;
                        lp += 1;
                    }
                    if lp - 1 < 0 {
                        return fault("zero-size string parameter");
                    }
                    vm.wr_bytes(dl(lp - 1), &[0])?;
                }
                _ => {}
            }
        } else if ty & 0x40 != 0 {
            match ty & 0x07 {
                0 => lp += 1,
                1 => lp = ((lp + 1) & !1) + 2,
                2 | 3 => lp = ((lp + 3) & !3) + 4,
                4 => {
                    lp += image_byte(vm, tip)? as i64;
                    tip += 1;
                }
                _ => {}
            }
        }
    }
    vm.objs[callee].ip = tip;
    vm.ip = tmp_ip;
    // halt caller, start callee in the same slice
    let c = vm.cur;
    vm.objs[c].ip = vm.ip;
    vm.objs[c].status = ObjStatus::Halted;
    vm.cur = callee;
    vm.objs[callee].status = ObjStatus::Running;
    vm.ip = vm.objs[callee].ip;
    vm.lctx = vm.objs[callee].local_idx;
    Ok(())
}

/// ObjectReturn + CopyLocalsToPars
fn object_return(vm: &mut Vm) -> R<()> {
    let callee = vm.cur;
    let caller_id = vm.objs[callee].u as usize;
    if caller_id == 0 || caller_id > vm.objs.len() {
        return fault("RETURN without a calling object");
    }
    let caller = caller_id - 1;
    vm.lctx = vm.objs[caller].local_idx;
    // CopyLocalsToPars
    let tmp_ip = vm.ip;
    vm.ip = vm.objs[caller].ip;
    let mut tip = vm.objs[callee].offset;
    let src = vm.objs[callee].local_idx as u16;
    let n = image_byte(vm, tip)?;
    tip += 1;
    let mut lp: i64 = 0;
    let sl = |lp: i64| Loc::Mem(Region::Loc(src), lp as u32);
    for _ in 0..n {
        let ty = image_byte(vm, tip)?;
        tip += 1;
        let res = vm.par()?;
        if ty & 0x40 != 0 {
            match ty & 0x07 {
                0 => {
                    let b = vm.rd_bytes::<1>(sl(lp))?;
                    vm.wr_bytes(res, &b)?;
                    lp += 1;
                }
                1 => {
                    lp = (lp + 1) & !1;
                    let b = vm.rd_bytes::<2>(sl(lp))?;
                    vm.wr_bytes(res, &b)?;
                    lp += 2;
                }
                2 | 3 => {
                    lp = (lp + 3) & !3;
                    let b = vm.rd_bytes::<4>(sl(lp))?;
                    vm.wr_bytes(res, &b)?;
                    lp += 4;
                }
                4 => {
                    let size = image_byte(vm, tip)? as i64;
                    tip += 1;
                    let mut flag = 1u8;
                    for k in 0..size {
                        if flag != 0 {
                            flag = vm.rd_bytes::<1>(sl(lp))?[0];
                        }
                        let d = vm.loc_add(res, k)?;
                        vm.wr_bytes(d, &[flag])?;
                        lp += 1;
                    }
                    let d = vm.loc_add(res, size - 1)?;
                    vm.wr_bytes(d, &[0])?;
                }
                _ => {}
            }
        } else if ty & 0x80 != 0 {
            match ty & 0x07 {
                0 => lp += 1,
                1 => lp = ((lp + 1) & !1) + 2,
                2 | 3 => lp = ((lp + 3) & !3) + 4,
                4 => {
                    lp += image_byte(vm, tip)? as i64;
                    tip += 1;
                }
                _ => {}
            }
        }
    }
    vm.objs[caller].ip = vm.ip;
    vm.ip = tmp_ip;
    // stop callee, resume caller
    vm.objs[callee].ip = vm.ip;
    vm.objs[callee].status = ObjStatus::Stopped;
    if vm.objs[callee].blocked {
        vm.objs[callee].blocked = false;
        vm.set_dispatch(Dispatch::StopBreak);
    }
    vm.cur = caller;
    vm.objs[caller].status = ObjStatus::Running;
    vm.ip = vm.objs[caller].ip;
    vm.lctx = vm.objs[caller].local_idx;
    Ok(())
}

/// ProgramInfo
fn program_info(vm: &mut Vm) -> R<()> {
    let cmd = vm.rd8()?;
    let prg = vm.rd16()?;
    let ours = prg == 1;
    match cmd as u8 {
        sub::program::OBJ_STOP => {
            let id = vm.rd16()? as u16 as usize;
            if ours && id >= 1 && id <= vm.objs.len() {
                vm.objs[id - 1].status = ObjStatus::Stopped;
            }
        }
        sub::program::OBJ_START => {
            let id = vm.rd16()? as u16 as usize;
            if ours {
                enqueue(vm, id);
            }
        }
        sub::program::GET_STATUS => {
            let s = if prg == 0 || ours { ObjStatus::Running.code() } else { ObjStatus::Stopped.code() };
            vm.wr8(s)?;
        }
        sub::program::GET_PRGRESULT => {
            vm.wr8(if ours { 1 } else { 0 })?;
        }
        sub::program::GET_SPEED => {
            let us = (vm.now / 1_000_000).max(1);
            let v = (vm.instructions() as f64 * 1e6 / us as f64) as i32;
            vm.wr32(if ours { v } else { 0 })?;
        }
        sub::program::SET_INSTR => {
            let n = vm.rd16()?;
            if (n as u16 as u32) <= PRG_PRIORITY {
                vm.priority = n as u32;
            }
        }
        _ => vm.set_dispatch(Dispatch::Fail(format!("PROGRAM_INFO sub code {cmd}"))),
    }
    Ok(())
}

/// Info (VM settings)
fn info(vm: &mut Vm, opc: u8) -> R<()> {
    let cmd = vm.rd8()?;
    match cmd as u8 {
        sub::vm::SET_ERROR => {
            vm.par()?;
        }
        sub::vm::GET_ERROR => vm.wr8(0)?,
        sub::vm::GET_VOLUME => {
            let v = vm.volume;
            vm.wr8(v)?;
        }
        sub::vm::SET_VOLUME => vm.volume = vm.rd8()?.clamp(0, 100),
        sub::vm::GET_MINUTES => {
            let v = vm.sleep_minutes;
            vm.wr8(v)?;
        }
        sub::vm::SET_MINUTES => vm.sleep_minutes = vm.rd8()?,
        _ => return unsupported(opc, Some(cmd)),
    }
    Ok(())
}

// ------------------------------------------------------------------------------- MATH

/// cMath
fn math(vm: &mut Vm, opc: u8) -> R<()> {
    use sub::math as m;
    let cmd = vm.rd8()?;
    let deg2rad = |x: f32| ((x as f64) * 0.0174532925) as f32;
    let rad2deg = |x: f32| ((x as f64) * 57.2957795) as f32;
    match cmd as u8 {
        m::EXP => {
            let x = vm.rdf()?;
            vm.wrf(x.exp())?;
        }
        m::POW => {
            let x = vm.rdf()?;
            let y = vm.rdf()?;
            vm.wrf(x.powf(y))?;
        }
        m::MOD8 => bin!(vm, rd8, wr8, |a, b| if b == 0 { 0 } else { a.wrapping_rem(b) }),
        m::MOD16 => bin!(vm, rd16, wr16, |a, b| if b == 0 { 0 } else { a.wrapping_rem(b) }),
        m::MOD32 => bin!(vm, rd32, wr32, |a, b| if b == 0 { 0 } else { a.wrapping_rem(b) }),
        m::MOD => {
            let x = vm.rdf()?;
            let y = vm.rdf()?;
            vm.wrf(((x as f64) % (y as f64)) as f32)?;
        }
        m::FLOOR => {
            let x = vm.rdf()?;
            vm.wrf(x.floor())?;
        }
        m::CEIL => {
            let x = vm.rdf()?;
            vm.wrf(x.ceil())?;
        }
        m::ROUND => {
            let x = vm.rdf()?;
            vm.wrf(if x < 0.0 { (x - 0.5).ceil() } else { (x + 0.5).floor() })?;
        }
        m::ABS => {
            let x = vm.rdf()?;
            vm.wrf(x.abs())?;
        }
        m::NEGATE => {
            let x = vm.rdf()?;
            vm.wrf(0.0 - x)?;
        }
        m::TRUNC => {
            // snprintf("%f") -> cut after Y decimals -> sscanf
            let x = vm.rdf()?;
            let y = vm.rd8()?.clamp(0, 9) as usize;
            let mut s = cfmt::fixed(x as f64, 6);
            if let Some(p) = s.find('.') {
                s.truncate((p + 1 + y).min(s.len()));
            }
            let v = cfmt::scan_f32(s.as_bytes()).unwrap_or(x);
            vm.wrf(v)?;
        }
        m::SQRT => {
            let x = vm.rdf()?;
            vm.wrf((x as f64).sqrt() as f32)?;
        }
        m::LOG => {
            let x = vm.rdf()?;
            vm.wrf((x as f64).log10() as f32)?;
        }
        m::LN => {
            let x = vm.rdf()?;
            vm.wrf((x as f64).ln() as f32)?;
        }
        m::SIN => {
            let x = vm.rdf()?;
            vm.wrf(deg2rad(x).sin())?;
        }
        m::COS => {
            let x = vm.rdf()?;
            vm.wrf(deg2rad(x).cos())?;
        }
        m::TAN => {
            let x = vm.rdf()?;
            vm.wrf(deg2rad(x).tan())?;
        }
        m::ASIN => {
            let x = vm.rdf()?;
            vm.wrf(rad2deg(x.asin()))?;
        }
        m::ACOS => {
            let x = vm.rdf()?;
            vm.wrf(rad2deg(x.acos()))?;
        }
        m::ATAN => {
            let x = vm.rdf()?;
            vm.wrf(rad2deg(x.atan()))?;
        }
        _ => return unsupported(opc, Some(cmd)),
    }
    Ok(())
}

// ---------------------------------------------------------------------------- STRINGS

/// VmMemoryResize path of Strings(): when the destination operand was a handle, the array is
/// resized to `need` elements first (`None` = resize failed, nothing is written).
fn str_dest(vm: &mut Vm, dest: Loc, handle: i32, need: i64) -> Option<Loc> {
    if handle >= 0 {
        if need > 0 {
            return resize(vm, handle, need.min(i32::MAX as i64) as i32);
        }
        return Some(dest);
    }
    Some(dest)
}

fn write_cstr(vm: &mut Vm, dest: Loc, s: &[u8]) -> R<()> {
    let mut b = s.to_vec();
    b.push(0);
    vm.wr_bytes(dest, &b)
}

/// snprintf(dest, size, ...) result bytes (without the terminating zero).
fn snprintf_bytes(s: &[u8], size: i64) -> Vec<u8> {
    if size <= 0 {
        // size_t conversion of a negative size: unlimited
        return s.to_vec();
    }
    s[..s.len().min(size as usize - 1)].to_vec()
}

/// Strings()
fn strings(vm: &mut Vm, opc: u8) -> R<()> {
    use sub::string as s;
    let cmd = vm.rd8()?;
    match cmd as u8 {
        s::GET_SIZE => {
            let l = vm.par()?;
            let n = vm.cstr(l).len() as i16;
            vm.wr16(n)?;
        }
        s::ADD => {
            let a = vm.par()?;
            let a = vm.cstr(a);
            let b = vm.par()?;
            let b = vm.cstr(b);
            let d = vm.par()?;
            let h = vm.handle;
            let mut r = a;
            r.extend_from_slice(&b);
            if let Some(d) = str_dest(vm, d, h, r.len() as i64 + 1) {
                write_cstr(vm, d, &r)?;
            }
        }
        s::COMPARE => {
            let a = vm.par()?;
            let a = vm.cstr(a);
            let b = vm.par()?;
            let b = vm.cstr(b);
            vm.wr8((a == b) as i8)?;
        }
        s::DUPLICATE => {
            let a = vm.par()?;
            let a = vm.cstr(a);
            let d = vm.par()?;
            let h = vm.handle;
            if let Some(d) = str_dest(vm, d, h, a.len() as i64 + 1) {
                write_cstr(vm, d, &a)?;
            }
        }
        s::VALUE_TO_STRING => {
            let v = vm.rdf()?;
            let fig = vm.rd8()?;
            let dec = vm.rd8()?;
            let d = vm.par()?;
            let h = vm.handle;
            let need = (fig as i64).abs() + 2;
            if let Some(d) = str_dest(vm, d, h, need) {
                let buf = value_to_string(v, fig, dec);
                vm.wr_bytes(d, &buf)?;
            }
        }
        s::NUMBER_TO_STRING => {
            let v = vm.rd16()?;
            let fig = vm.rd8()?;
            let d = vm.par()?;
            let h = vm.handle;
            if let Some(d) = str_dest(vm, d, h, fig as i64 + 2) {
                let txt = if fig >= 0 {
                    let mut t = format!("{:0w$}", v.unsigned_abs(), w = if v < 0 { (fig as usize).saturating_sub(1) } else { fig as usize });
                    if v < 0 {
                        t.insert(0, '-');
                    }
                    t
                } else {
                    format!("{:<w$}", v, w = (-(fig as i32)) as usize)
                };
                let b = snprintf_bytes(txt.as_bytes(), fig as i64 + 1);
                write_cstr(vm, d, &b)?;
            }
        }
        s::STRING_TO_VALUE => {
            let l = vm.par()?;
            let mut txt = vm.cstr(l);
            for (i, c) in txt.iter_mut().enumerate() {
                if *c == b',' {
                    *c = b'.';
                    let p = vm.loc_add(l, i as i64)?;
                    vm.wr_bytes(p, b".")?;
                }
            }
            let v = cfmt::scan_f32(&txt).unwrap_or(0.0);
            vm.wrf(v)?;
        }
        s::STRIP => {
            let a = vm.par()?;
            let a = vm.cstr(a);
            let d = vm.par()?;
            let h = vm.handle;
            if let Some(d) = str_dest(vm, d, h, a.len() as i64 + 1) {
                let r: Vec<u8> = a.into_iter().filter(|&c| c != b' ').collect();
                write_cstr(vm, d, &r)?;
            }
        }
        s::SUB => {
            let a = vm.par()?;
            let a = vm.cstr(a);
            let b = vm.par()?;
            let b = vm.cstr(b);
            let d = vm.par()?;
            let h = vm.handle;
            let start = b.len();
            if let Some(d) = str_dest(vm, d, h, a.len() as i64 + 1) {
                // snprintf(Buffer,1024,"%s",strstr(s1,s2)) – glibc prints "(null)" when not found
                let found = if b.is_empty() { Some(0) } else { a.windows(b.len()).position(|w| w == b.as_slice()) };
                let mut buf = match found {
                    Some(i) => a[i..].to_vec(),
                    None => b"(null)".to_vec(),
                };
                buf.truncate(1023);
                let r = if start <= buf.len() { buf[start..].to_vec() } else { Vec::new() };
                write_cstr(vm, d, &r)?;
            }
        }
        s::VALUE_FORMATTED | s::NUMBER_FORMATTED => {
            let arg = if cmd as u8 == s::VALUE_FORMATTED { Arg::F(vm.rdf()? as f64) } else { Arg::I(vm.rd32()?) };
            let f = vm.par()?;
            let f = vm.cstr(f);
            let mut fig = vm.rd8()? as i64;
            let d = vm.par()?;
            let h = vm.handle;
            let mut buf = cfmt::printf_one(&f, arg);
            buf.truncate(1023);
            let mut dest = Some(d);
            if h >= 0 {
                let n = buf.len() as i64 + 1;
                dest = resize(vm, h, n as i32);
                fig = n as i8 as i64;
            }
            if let Some(d) = dest {
                if fig != 0 {
                    let b = snprintf_bytes(&buf, fig);
                    write_cstr(vm, d, &b)?;
                }
            }
        }
        _ => return unsupported(opc, Some(cmd)),
    }
    Ok(())
}

/// STRINGS(VALUE_TO_STRING) result incl. the terminating zero (Strings(), VALUE_TO_STRING).
pub(crate) fn value_to_string(v: f32, figures: i8, decimals: i8) -> Vec<u8> {
    let mut out = Vec::new();
    if v.is_nan() {
        if figures < 0 {
            // "----    "
            let f = figures.wrapping_neg() as i32;
            let mut t = 0;
            while t < 4 && t < f {
                out.push(b'-');
                t += 1;
            }
            while t < f {
                out.push(b' ');
                t += 1;
            }
        } else {
            // "    ----"
            let f = figures as i32;
            let mut t = 0;
            while t < f - 4 {
                out.push(b' ');
                t += 1;
            }
            while t < f {
                out.push(b'-');
                t += 1;
            }
        }
        out.push(0);
        return out;
    }
    let (txt, size) = if figures >= 0 {
        let body = cfmt::fixed(v as f64, decimals as i32);
        let w = figures as usize;
        (if body.len() < w { " ".repeat(w - body.len()) + &body } else { body }, figures as i64 + 1)
    } else {
        (cfmt::fixed(v as f64, decimals as i32), -(figures as i64) + 1)
    };
    out = snprintf_bytes(txt.as_bytes(), size);
    out.push(0);
    if decimals != 0 {
        // strip trailing zeroes
        let mut f = (out.len() - 1) as i8 as i32;
        while f > 0 && (f as usize) < out.len() && (out[f as usize] == b'0' || out[f as usize] == 0) {
            out[f as usize] = 0;
            f -= 1;
        }
        if f >= 0 && (f as usize) < out.len() && out[f as usize] == b'.' {
            out[f as usize] = 0;
        }
        if let Some(z) = out.iter().position(|&c| c == 0) {
            out.truncate(z + 1);
        }
    }
    out
}

// ------------------------------------------------------------------------------ ARRAY

/// cMemoryResize: returns the array data location (`None` = failed).
pub(crate) fn resize(vm: &mut Vm, h: i32, elems: i32) -> Option<Loc> {
    let a = vm.arrays.get_mut(usize::try_from(h).ok()?)?.as_mut()?;
    let size = (elems as i64) * a.esize as i64 + DESCR_SIZE;
    let size = size as i32 as u32 as i64; // GBINDEX arithmetic
    if size <= 0 || size > MAX_ARRAY_SIZE || elems < 0 {
        return None;
    }
    let bytes = elems as usize * a.esize as usize;
    if bytes > MAX_ARRAY_BYTES {
        return None;
    }
    a.data.resize(bytes, 0);
    a.elems = elems;
    Some(Loc::Mem(Region::Arr(h as u16), 0))
}

fn write_elem(vm: &mut Vm, h: i32, index: i32, pv: Loc) -> R<()> {
    let (ty, esize) = match vm.array(h) {
        Some(a) => (a.ty, a.esize),
        None => return fault("array vanished"),
    };
    let dst = Loc::Mem(Region::Arr(h as u16), index as u32 * esize);
    match ty {
        0 => {
            let v = vm.ld8(pv)?;
            vm.st8(dst, v)
        }
        1 => {
            let v = vm.ld16(pv)?;
            vm.st16(dst, v)
        }
        _ => {
            let v = vm.ld32(pv)?;
            vm.st32(dst, v)
        }
    }
}

/// cMemoryArray
fn array(vm: &mut Vm, opc: u8, pos: usize) -> R<()> {
    use sub::array as a;
    let cmd = vm.rd8()?;
    let mut dsp: Option<Dispatch> = Some(Dispatch::Busy(None));
    match cmd as u8 {
        a::CREATE8 | a::CREATE16 | a::CREATE32 | a::CREATEF => {
            let mut elems = vm.rd32()?;
            let (ty, esize) = match cmd as u8 {
                a::CREATE8 => (0u8, 1u32),
                a::CREATE16 => (1, 2),
                a::CREATE32 => (2, 4),
                _ => (3, 4),
            };
            if ty == 0 && elems < 0 {
                elems = 0;
            }
            let isize = (elems.wrapping_mul(esize as i32).wrapping_add(DESCR_SIZE as i32)) as u32 as i64;
            let free = vm.cfg.memory_free_kb as i64;
            let mut handle: i16 = -1;
            // cMemoryAlloc: lowest free handle (handle 0 holds the program's own memory)
            if isize > 0 && isize <= MAX_ARRAY_SIZE && (isize + 1023) / 1024 < free - 100 && (isize as usize) <= MAX_ARRAY_BYTES {
                if let Some(h) = (1..MAX_HANDLES).find(|&h| vm.arrays[h].is_none()) {
                    vm.arrays[h] = Some(Array { ty, esize, elems, data: vec![0; elems.max(0) as usize * esize as usize] });
                    handle = h as i16;
                }
            }
            dsp = if handle >= 0 { Some(Dispatch::NoBreak) } else { Some(Dispatch::Fail(format!("ARRAY({}) of {elems} elements failed", if ty == 3 { "CREATEF" } else { "CREATE" }))) };
            vm.wr16(handle)?;
        }
        a::SIZE => {
            let h = vm.rd16()? as i32;
            let n = vm.array(h).map(|x| x.elems).unwrap_or(0);
            vm.wr32(n)?;
            dsp = Some(Dispatch::NoBreak);
        }
        a::RESIZE => {
            let h = vm.rd16()? as i32;
            let n = vm.rd32()?;
            dsp = Some(if resize(vm, h, n).is_some() { Dispatch::NoBreak } else { Dispatch::Fail(format!("ARRAY(RESIZE) of handle {h} to {n} failed")) });
        }
        a::DELETE => {
            let h = vm.rd16()? as i32;
            // handle 0 is the program's own memory pool; freeing it is not simulated
            if h > 0 && (h as usize) < MAX_HANDLES {
                vm.arrays[h as usize] = None;
            }
            dsp = Some(Dispatch::NoBreak);
        }
        a::FILL => {
            let h = vm.rd16()? as i32;
            if let Some((ty, esize, n)) = vm.array(h).map(|x| (x.ty, x.esize, x.elems)) {
                let v = vm.par()?;
                let bytes: Vec<u8> = match ty {
                    0 => vec![vm.ld8(v)? as u8],
                    1 => vm.ld16(v)?.to_le_bytes().to_vec(),
                    _ => vm.ld32(v)?.to_le_bytes().to_vec(),
                };
                for i in 0..n.max(0) as u32 {
                    vm.wr_bytes(Loc::Mem(Region::Arr(h as u16), i * esize), &bytes)?;
                }
                dsp = Some(Dispatch::NoBreak);
            }
            // invalid handle: DspStat stays BUSYBREAK -> the object retries forever
        }
        a::COPY => {
            let hs = vm.rd16()? as i32;
            let hd = vm.rd16()? as i32;
            dsp = Some(Dispatch::Fail(format!("ARRAY(COPY) {hs} -> {hd} failed")));
            if let (Some(s), Some(d)) = (vm.array(hs).cloned(), vm.array(hd).map(|x| x.ty)) {
                if s.ty == d && resize(vm, hd, s.elems).is_some() {
                    let n = s.elems.max(0) as usize * s.esize as usize;
                    vm.wr_bytes(Loc::Mem(Region::Arr(hd as u16), 0), &s.data[..n])?;
                    dsp = Some(Dispatch::NoBreak);
                }
            }
        }
        a::INIT8 | a::INIT16 | a::INIT32 | a::INITF => {
            let h = vm.rd16()? as i32;
            let index = vm.rd32()?;
            let n = vm.rd32()?;
            dsp = Some(Dispatch::Fail(format!("ARRAY(INIT) of handle {h} out of range")));
            if let Some(elems) = vm.array(h).map(|x| x.elems) {
                if index >= 0 && (index as i64 + n as i64) <= elems as i64 {
                    let size = match cmd as u8 {
                        a::INIT8 => 1,
                        a::INIT16 => 2,
                        _ => 4,
                    };
                    for k in 0..n.max(0) {
                        let v = vm.par()?;
                        let bytes: Vec<u8> = match size {
                            1 => vec![vm.ld8(v)? as u8],
                            2 => vm.ld16(v)?.to_le_bytes().to_vec(),
                            _ => vm.ld32(v)?.to_le_bytes().to_vec(),
                        };
                        // c_memory.c indexes with the INIT variant's type (pData8[Index] ...)
                        let at = (index + k) as u32 * size as u32;
                        vm.wr_bytes(Loc::Mem(Region::Arr(h as u16), at), &bytes)?;
                    }
                    dsp = Some(Dispatch::NoBreak);
                }
            }
        }
        a::READ_CONTENT => {
            let prg = vm.rd16()?;
            let h = vm.rd16()? as i32;
            let index = vm.rd32()?;
            let bytes = vm.rd32()?;
            let d = vm.par()?;
            let dh = vm.handle;
            dsp = Some(Dispatch::Fail("ARRAY(READ_CONTENT) failed".into()));
            if prg == -1 || prg == 1 {
                if let Some(src) = vm.array(h).cloned() {
                    let dest = if dh >= 0 { resize(vm, dh, bytes) } else { Some(d) };
                    if let (true, Some(dest)) = (index >= 0, dest) {
                        let total = src.elems.max(0) as i64 * src.esize as i64;
                        let mut out = Vec::new();
                        for k in 0..bytes.max(0) as i64 {
                            let i = index as i64 + k;
                            out.push(if i < total { src.data[i as usize] } else { 0 });
                        }
                        vm.wr_bytes(dest, &out)?;
                        dsp = Some(Dispatch::NoBreak);
                    }
                }
            }
        }
        a::WRITE_CONTENT => {
            let prg = vm.rd16()?;
            let h = vm.rd16()? as i32;
            let index = vm.rd32()?;
            let bytes = vm.rd32()?;
            let s = vm.par()?;
            dsp = Some(Dispatch::Fail("ARRAY(WRITE_CONTENT) failed".into()));
            if prg == -1 || prg == 1 {
                if let Some(esize) = vm.array(h).map(|x| x.esize as i64) {
                    let elems = (index as i64 + bytes as i64 + esize - 1) / esize;
                    let isize = elems * esize;
                    if index >= 0 && resize(vm, h, elems as i32).is_some() {
                        for k in 0..bytes.max(0) as i64 {
                            let i = index as i64 + k;
                            if i >= isize {
                                break;
                            }
                            let b = byte_or_zero(vm, s, k);
                            vm.wr_bytes(Loc::Mem(Region::Arr(h as u16), i as u32), &[b])?;
                        }
                        dsp = Some(Dispatch::NoBreak);
                    }
                }
            }
        }
        a::READ_SIZE => {
            let prg = vm.rd16()?;
            let h = vm.rd16()? as i32;
            let n = if prg == -1 || prg == 1 { vm.array(h).map(|x| x.elems.wrapping_mul(x.esize as i32)).unwrap_or(0) } else { 0 };
            vm.wr32(n)?;
            dsp = Some(Dispatch::NoBreak);
        }
        _ => return unsupported(opc, Some(cmd)),
    }
    match dsp {
        Some(Dispatch::Busy(w)) => vm.busy(pos, w),
        Some(d) => vm.set_dispatch(d),
        None => {}
    }
    Ok(())
}

// ------------------------------------------------------------------------------ sound

fn sound(vm: &mut Vm, opc: u8) -> R<()> {
    use sub::sound as s;
    let cmd = vm.rd8()?;
    let time = vm.time();
    match cmd as u8 {
        s::BREAK => {
            vm.sound.until = None;
            vm.sound_log.push(SoundEvent { time, kind: SoundEventKind::Break, frequency: 0, duration_ms: 0, volume: 0, file: String::new() });
        }
        s::TONE => {
            let vol = vm.rd8()?;
            let freq = vm.rd16()? as u16;
            let dur = vm.rd16()? as u16;
            vm.sound.until = Some(if dur > 0 { vm.now + dur as u64 * PS_PER_MS } else { u64::MAX });
            vm.sound_log.push(SoundEvent { time, kind: SoundEventKind::Tone, frequency: freq, duration_ms: dur, volume: vol.clamp(0, 100) as u8, file: String::new() });
        }
        s::PLAY | s::REPEAT => {
            let vol = vm.rd8()?;
            let l = vm.par()?;
            let name = String::from_utf8_lossy(&vm.cstr(l)).into_owned();
            let repeat = cmd as u8 == s::REPEAT;
            let dur = (vm.cfg.sound_file_duration_s.max(0.0) * 1e12) as u64;
            vm.sound.until = Some(if repeat { u64::MAX } else { vm.now + dur });
            let kind = if repeat { SoundEventKind::RepeatFile } else { SoundEventKind::File };
            vm.sound_log.push(SoundEvent { time, kind, frequency: 0, duration_ms: 0, volume: vol.clamp(0, 100) as u8, file: name });
        }
        s::SERVICE => {}
        _ => return unsupported(opc, Some(cmd)),
    }
    Ok(())
}

// ----------------------------------------------------------------------------- inputs

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dev {
    Sensor(usize),
    Motor(usize),
    None,
}

fn dev_of(device: i32) -> Dev {
    match device {
        0..=3 => Dev::Sensor(device as usize),
        16..=19 => Dev::Motor(device as usize - 16),
        _ => Dev::None,
    }
}

/// cInputGetDevice: No + Layer * INPUT_PORTS
fn input_dev(vm: &mut Vm) -> R<Dev> {
    let layer = vm.rd8()? as i32;
    let no = vm.rd8()? as i32;
    Ok(dev_of(((no + layer * 4) as i8) as i32))
}

fn device_type(vm: &Vm, device: i8) -> i8 {
    match dev_of(device as i32) {
        Dev::Sensor(i) => vm.sensors[i].kind.type_id(),
        Dev::Motor(i) => vm.motors.m[i].type_id(),
        Dev::None => 126,
    }
}

fn connected(vm: &Vm, d: Dev) -> bool {
    match d {
        Dev::Sensor(i) => vm.sensors[i].kind != SensorKind::None,
        Dev::Motor(_) => true,
        Dev::None => false,
    }
}

fn set_mode(vm: &mut Vm, d: Dev, mode: i8) {
    if let Dev::Sensor(i) = d {
        if mode != -1 && vm.sensors[i].kind != SensorKind::None {
            let (now, sw) = (vm.now, vm.switch_ps);
            vm.sensors[i].set_mode(mode, now, sw);
        }
    }
}

fn read_si(vm: &mut Vm, d: Dev, mode: i8) -> f32 {
    match d {
        Dev::Sensor(i) => {
            if vm.sensors[i].dev_busy(vm.now) {
                f32::NAN
            } else {
                vm.sensors[i].si(0)
            }
        }
        Dev::Motor(i) => motor_si(vm, i, mode),
        Dev::None => f32::NAN,
    }
}

/// Motor data in the requested mode (0 degrees, 1 rotations, 2 speed %).
fn motor_si(vm: &mut Vm, i: usize, mode: i8) -> f32 {
    vm.motors.sync(vm.now);
    let m = &vm.motors.m[i];
    match mode {
        1 => m.tacho_sensor() as f32 / 360.0,
        2 => m.speed_pct() as f32,
        _ => m.tacho_sensor() as f32,
    }
}

/// Percent value (approximation: SI value clamped to 0..100, touch 0/100).
fn to_pct(vm: &Vm, d: Dev, v: f32) -> i8 {
    if v.is_nan() {
        return DATA8_NAN;
    }
    let v = match d {
        Dev::Sensor(i) if vm.sensors[i].kind == SensorKind::Touch && vm.sensors[i].mode == 0 => v * 100.0,
        _ => v,
    };
    v.clamp(0.0, 100.0) as i8
}

/// cInputDevice
fn input_device(vm: &mut Vm, opc: u8, pos: usize) -> R<()> {
    use sub::input as s;
    let cmd = vm.rd8()?;
    match cmd as u8 {
        s::CAL_MINMAX => {
            for _ in 0..4 {
                vm.par()?;
            }
        }
        s::CAL_MIN | s::CAL_MAX => {
            for _ in 0..3 {
                vm.par()?;
            }
        }
        s::CAL_DEFAULT => {
            vm.par()?;
            vm.par()?;
        }
        s::CLR_ALL => {
            // ClrLayer: clear changes/bumps, OUTPUT_RESET + OUTPUT_CLR_COUNT of all motors
            let layer = vm.rd8()?;
            if layer == 0 || layer == -1 {
                for sn in vm.sensors.iter_mut() {
                    sn.changes = 0.0;
                    sn.bumps = 0.0;
                }
                vm.motors.sync(vm.now);
                vm.motors.reset(0x0F);
                vm.motors.clr_count(0x0F);
            }
        }
        s::STOP_ALL => {
            vm.rd8()?;
            vm.motors.sync(vm.now);
            vm.motors.prg_stop();
        }
        s::GET_TYPEMODE => {
            let d = input_dev(vm)?;
            let (t, m) = match d {
                Dev::Sensor(i) => (vm.sensors[i].kind.type_id(), vm.sensors[i].mode),
                Dev::Motor(i) => (vm.motors.m[i].type_id(), 0),
                Dev::None => (126, 0),
            };
            vm.wr8(t)?;
            vm.wr8(m)?;
        }
        s::GET_CONNECTION => {
            let d = input_dev(vm)?;
            let c: i8 = match d {
                Dev::Sensor(i) => match vm.sensors[i].kind {
                    SensorKind::None => 126,
                    SensorKind::Touch => 121,
                    _ => 122,
                },
                Dev::Motor(_) => 125,
                Dev::None => 126,
            };
            vm.wr8(c)?;
        }
        s::GET_CHANGES | s::GET_BUMPS => {
            let d = input_dev(vm)?;
            let v = match d {
                Dev::Sensor(i) if connected(vm, d) => {
                    if cmd as u8 == s::GET_CHANGES {
                        vm.sensors[i].changes
                    } else {
                        vm.sensors[i].bumps
                    }
                }
                _ => 0.0,
            };
            vm.wrf(v)?;
        }
        s::CLR_CHANGES => {
            if let Dev::Sensor(i) = input_dev(vm)? {
                vm.sensors[i].changes = 0.0;
                vm.sensors[i].bumps = 0.0;
            }
        }
        s::READY_PCT | s::READY_RAW | s::READY_SI => ready(vm, cmd as u8, pos)?,
        _ => return unsupported(opc, Some(cmd)),
    }
    Ok(())
}

/// INPUT_DEVICE(READY_SI/READY_PCT/READY_RAW, layer, no, type, mode, values, ...)
fn ready(vm: &mut Vm, cmd: u8, pos: usize) -> R<()> {
    let d = input_dev(vm)?;
    let _ty = vm.rd8()?;
    let mode = vm.rd8()?;
    let values = vm.rd8()?;
    let owner = (vm.cur + 1) as u16;
    let now = vm.now;
    let mut busy = false;
    let mut wake = None;
    let mut done = 0i32;
    let write = |vm: &mut Vm, v: f32| -> R<()> {
        match cmd {
            sub::input::READY_PCT => {
                let p = to_pct(vm, d, v);
                vm.wr8(p)
            }
            sub::input::READY_RAW => vm.wr32(if v.is_nan() { DATA32_NAN } else { v as i32 }),
            _ => vm.wrf(v),
        }
    };
    match d {
        Dev::Sensor(i) if connected(vm, d) => {
            let want = if mode == -1 { vm.sensors[i].mode } else { mode };
            if !vm.sensors[i].busy_flag && vm.sensors[i].mode != want {
                if vm.sensors[i].owner == 0 || vm.sensors[i].owner == owner {
                    vm.sensors[i].owner = owner;
                    let sw = vm.switch_ps;
                    vm.sensors[i].set_mode(want, now, sw);
                    vm.sensors[i].busy_flag = false;
                } else {
                    busy = true;
                    wake = Some(vm.sensors[i].busy_until.max(now + 1));
                }
            }
            if !busy {
                if vm.sensors[i].dev_busy(now) {
                    busy = true;
                    wake = Some(vm.sensors[i].busy_until);
                    if !vm.sensors[i].busy_flag {
                        vm.sensors[i].timeout_until = now + MAX_DEVICE_BUSY_PS;
                        vm.sensors[i].busy_flag = true;
                    } else if now >= vm.sensors[i].timeout_until {
                        vm.sensors[i].owner = 0;
                        vm.sensors[i].busy_flag = false;
                        busy = false;
                    }
                } else {
                    while done < values as i32 && done < 8 {
                        let v = vm.sensors[i].si(done as usize);
                        write(vm, v)?;
                        done += 1;
                    }
                }
            }
            if !vm.sensors[i].dev_busy(now) {
                vm.sensors[i].owner = 0;
                vm.sensors[i].busy_flag = false;
            }
        }
        Dev::Motor(i) => {
            while done < values as i32 && done < 8 {
                let v = if done == 0 { motor_si(vm, i, if mode == -1 { 0 } else { mode }) } else { f32::NAN };
                write(vm, v)?;
                done += 1;
            }
        }
        _ => {
            // device not present: SetInstructions(0) and NaN results
            vm.priority = 0;
        }
    }
    if busy {
        vm.busy(pos, wake);
    } else {
        while done < values as i32 {
            write(vm, f32::NAN)?;
            done += 1;
        }
    }
    Ok(())
}

fn out_layer(vm: &mut Vm) -> R<()> {
    let layer = vm.rd8()?;
    if layer != 0 {
        return fault(format!("daisy-chain layer {layer} is not simulated"));
    }
    vm.motors.sync(vm.now);
    Ok(())
}

// ------------------------------------------------------------------------- UI (c_ui.c)

fn next_ui_tick(vm: &Vm) -> u64 {
    let t = UI_TICK_MS as u64 * PS_PER_MS;
    (vm.now / t + 1) * t
}

fn ui_read(vm: &mut Vm, opc: u8) -> R<()> {
    use sub::ui_read as s;
    let cmd = vm.rd8()?;
    match cmd as u8 {
        s::GET_VBATT => vm.wrf(8.0)?,
        s::GET_IBATT => vm.wrf(0.15)?,
        s::GET_TBATT => vm.wrf(0.0)?,
        s::GET_IINT => vm.wrf(0.1)?,
        s::GET_IMOTOR => vm.wrf(0.0)?,
        s::GET_LBATT => vm.wr8(100)?,
        s::GET_EVENT | s::KEY | s::GET_SHUTDOWN | s::GET_WARNING => vm.wr8(0)?,
        s::GET_SDCARD | s::GET_USBSTICK => {
            vm.wr8(0)?;
            vm.wr32(0)?;
            vm.wr32(0)?;
        }
        _ => return unsupported(opc, Some(cmd)),
    }
    Ok(())
}

fn ui_write(vm: &mut Vm, opc: u8) -> R<()> {
    use sub::ui_write as s;
    let cmd = vm.rd8()?;
    match cmd as u8 {
        s::LED => {
            let v = vm.rd8()?;
            vm.ui.set_led(v);
        }
        s::WRITE_FLUSH | s::INIT_RUN | s::UPDATE_RUN | s::GRAPH_SAMPLE => {}
        s::PUT_STRING | s::VALUE8 | s::VALUE16 | s::VALUE32 | s::VALUEF | s::STAMP | s::SET_BUSY | s::POWER | s::TERMINAL | s::SET_TESTPIN | s::SCREEN_BLOCK => {
            vm.par()?;
        }
        s::FLOATVALUE => {
            for _ in 0..3 {
                vm.par()?;
            }
        }
        _ => return unsupported(opc, Some(cmd)),
    }
    Ok(())
}

/// cUiButton
fn ui_button(vm: &mut Vm, opc: u8, pos: usize) -> R<()> {
    use sub::ui_button as s;
    let cmd = vm.rd8()?;
    match cmd as u8 {
        s::PRESS | s::RELEASE => {
            let b = vm.rd8()?;
            vm.ui.set_press(b, cmd as u8 == s::PRESS);
        }
        s::SHORTPRESS | s::GET_BUMBED | s::PRESSED | s::LONGPRESS | s::TESTSHORTPRESS | s::TESTLONGPRESS => {
            let b = vm.rd8()?;
            let r = match cmd as u8 {
                s::SHORTPRESS => vm.ui.get_short(b),
                s::GET_BUMBED => vm.ui.get_bumbed(b),
                s::PRESSED => vm.ui.get_press(b),
                s::LONGPRESS => vm.ui.get_long(b),
                s::TESTSHORTPRESS => vm.ui.test_short(b),
                _ => vm.ui.test_long(b),
            };
            vm.wr8(r as i8)?;
        }
        s::FLUSH => vm.ui.flush(),
        s::WAIT_FOR_PRESS => {
            if !vm.ui.test_short(7) {
                let w = next_ui_tick(vm);
                vm.busy(pos, Some(w));
            }
        }
        s::GET_HORZ | s::GET_VERT => {
            let (lo, hi) = if cmd as u8 == s::GET_HORZ { (5, 4) } else { (1, 3) };
            let mut r = 0i16;
            if vm.ui.get_short(lo) {
                r = -1;
            }
            if vm.ui.get_short(hi) {
                r = 1;
            }
            vm.wr16(r)?;
        }
        s::SET_BACK_BLOCK => vm.ui.back_blocked = vm.rd8()? != 0,
        s::GET_BACK_BLOCK => {
            let b = vm.ui.back_blocked as i8;
            vm.wr8(b)?;
        }
        s::GET_CLICK => {
            let c = vm.ui.click as i8;
            vm.ui.click = false;
            vm.wr8(c)?;
        }
        _ => return unsupported(opc, Some(cmd)),
    }
    Ok(())
}

fn log_text(vm: &mut Vm, x: i16, y: i16, color: i8, text: &[u8]) {
    let time = vm.time();
    let font = vm.ui.font as u8;
    vm.text_log.push(TextEvent { time, x, y, font, text: String::from_utf8_lossy(text).into_owned(), color: color as u8 });
}

fn draw_text(vm: &mut Vm, color: i8, x: i16, y: i16, font: i8, text: &[u8]) -> u64 {
    let mut ops = 0;
    let f = vm.ui.fonts.get(font).clone();
    vm.ui.draw.draw_text(&mut ops, color, x, y, &f, text);
    ops
}

/// UI_DRAW(VALUE) text (cUiDraw VALUE: snprintf(GBuffer,24,...) and GBuffer[Figures] = 0).
pub(crate) fn draw_value_text(v: f32, figures: i8, decimals: i8) -> Vec<u8> {
    let mut fig = figures as i32;
    let mut buf: Vec<u8>;
    if v.is_nan() {
        buf = vec![b'-'; fig.max(0) as usize];
    } else {
        let txt = if fig < 0 {
            fig = -fig;
            cfmt::fixed(v as f64, decimals as i32)
        } else {
            let body = cfmt::fixed(v as f64, decimals as i32);
            let w = fig as usize;
            if body.len() < w {
                " ".repeat(w - body.len()) + &body
            } else {
                body
            }
        };
        buf = txt.into_bytes();
        buf.truncate(23);
        if buf.first() == Some(&b'-') {
            fig = (fig + 1) as i8 as i32;
        }
    }
    let fig = fig.clamp(0, 24) as usize;
    if fig < buf.len() {
        buf.truncate(fig);
    }
    buf
}

/// cUiDraw
fn ui_draw(vm: &mut Vm, opc: u8) -> R<()> {
    use sub::ui_draw as s;
    vm.ui.user_draw();
    let cmd = vm.rd8()?;
    let mut ops: u64 = 0;
    match cmd as u8 {
        s::UPDATE => {
            vm.ui.update_lcd();
            vm.ui.screen_busy = false;
        }
        s::CLEAN => {
            vm.ui.font = NORMAL_FONT as i8;
            vm.ui.draw.clear();
            ops += crate::lcd::LCD_BUFFER_SIZE as u64;
            vm.ui.screen_busy = true;
        }
        s::FILLRECT | s::RECT | s::LINE => {
            let c = vm.rd8()?;
            let x = vm.rd16()?;
            let y = vm.rd16()?;
            let x1 = vm.rd16()?;
            let y1 = vm.rd16()?;
            match cmd as u8 {
                s::FILLRECT => vm.ui.draw.fill_rect(&mut ops, c, x, y, x1, y1),
                s::RECT => vm.ui.draw.rect(&mut ops, c, x, y, x1, y1),
                _ => vm.ui.draw.draw_line(&mut ops, c, x, y, x1, y1),
            }
            vm.ui.screen_busy = true;
        }
        s::INVERSERECT => {
            let x = vm.rd16()?;
            let y = vm.rd16()?;
            let x1 = vm.rd16()?;
            let y1 = vm.rd16()?;
            vm.ui.draw.inverse_rect(&mut ops, x, y, x1, y1);
            vm.ui.screen_busy = true;
        }
        s::PIXEL => {
            let c = vm.rd8()?;
            let x = vm.rd16()?;
            let y = vm.rd16()?;
            vm.ui.draw.draw_pixel(&mut ops, c, x, y);
            vm.ui.screen_busy = true;
        }
        s::DOTLINE => {
            let c = vm.rd8()?;
            let x = vm.rd16()?;
            let y = vm.rd16()?;
            let x1 = vm.rd16()?;
            let y1 = vm.rd16()?;
            let on = vm.rd16()?;
            let off = vm.rd16()?;
            vm.ui.draw.draw_dot_line(&mut ops, c, x, y, x1, y1, on, off);
            vm.ui.screen_busy = true;
        }
        s::CIRCLE | s::FILLCIRCLE => {
            let c = vm.rd8()?;
            let x = vm.rd16()?;
            let y = vm.rd16()?;
            let r = vm.rd16()?;
            if r != 0 {
                if cmd as u8 == s::CIRCLE {
                    vm.ui.draw.draw_circle(&mut ops, c, x, y, r);
                } else {
                    vm.ui.draw.draw_filled_circle(&mut ops, c, x, y, r);
                }
                vm.ui.screen_busy = true;
            }
        }
        s::TEXT => {
            let c = vm.rd8()?;
            let x = vm.rd16()?;
            let y = vm.rd16()?;
            let l = vm.par()?;
            let text = vm.cstr(l);
            let font = vm.ui.font;
            ops += draw_text(vm, c, x, y, font, &text);
            log_text(vm, x, y, c, &text);
            vm.ui.screen_busy = true;
        }
        s::VALUE => {
            let c = vm.rd8()?;
            let x = vm.rd16()?;
            let y = vm.rd16()?;
            let v = vm.rdf()?;
            let fig = vm.rd8()?;
            let dec = vm.rd8()?;
            let text = draw_value_text(v, fig, dec);
            let font = vm.ui.font;
            ops += draw_text(vm, c, x, y, font, &text);
            log_text(vm, x, y, c, &text);
            vm.ui.screen_busy = true;
        }
        s::VIEW_VALUE => {
            let c = vm.rd8()?;
            let x = vm.rd16()?;
            let y = vm.rd16()?;
            let v = vm.rdf()?;
            let fig = vm.rd8()?;
            let dec = vm.rd8()?;
            ops += view_value(vm, c, x, y, v, fig, dec);
            vm.ui.screen_busy = true;
        }
        s::ICON => {
            // icon bitmaps are LEGO's and not available: nothing is drawn
            for _ in 0..5 {
                vm.par()?;
            }
            vm.ui.screen_busy = true;
        }
        s::BMPFILE | s::PICTURE => {
            // files / image pointers are not available: nothing is drawn (as when the file is missing)
            for _ in 0..4 {
                vm.par()?;
            }
        }
        s::SELECT_FONT => {
            vm.ui.font = vm.rd8()?.clamp(0, 3);
        }
        s::TOPLINE => vm.ui.top_line = vm.rd8()? != 0,
        s::FILLWINDOW => {
            let c = vm.rd8()?;
            let y = vm.rd16()?;
            let y1 = vm.rd16()?;
            vm.ui.font = NORMAL_FONT as i8;
            fill_window(vm, c, y, y1);
            ops += crate::lcd::LCD_BUFFER_SIZE as u64;
            vm.ui.screen_busy = true;
        }
        s::SCROLL => {
            let y = vm.rd16()?;
            if y > 0 && (y as usize) < crate::lcd::LCD_HEIGHT {
                vm.ui.draw.scroll(&mut ops, y);
            }
        }
        s::STORE => {
            let n = vm.rd8()?;
            vm.ui.store(n);
        }
        s::RESTORE => {
            let n = vm.rd8()?;
            if vm.ui.restore(n) {
                vm.ui.screen_busy = true;
            }
        }
        _ => return unsupported(opc, Some(cmd)),
    }
    vm.add_pixel_cost(ops);
    Ok(())
}

/// cUiDraw FILLWINDOW
fn fill_window(vm: &mut Vm, color: i8, y: i16, y1: i16) {
    const S: i32 = 23;
    let size = crate::lcd::LCD_BUFFER_SIZE as i32;
    if (y as i32 + y1 as i32) >= 128 {
        return;
    }
    let set = |i: i32, v: u8, lcd: &mut crate::lcd::Lcd| {
        if (0..size).contains(&i) {
            if let Some(b) = lcd.byte_mut(i as usize) {
                *b = v;
            }
        }
    };
    if color == 0 || color == 1 {
        let start = (y as i32 * S) as i16 as i32;
        let len = if y1 != 0 { (y1 as i32 * S) as i16 as i32 } else { (size - start) as i16 as i32 };
        let v = if color != 0 { 0xFF } else { 0 };
        for i in start..start.saturating_add(len.max(0)) {
            set(i, v, &mut vm.ui.draw);
        }
    } else {
        let y1 = if y1 == 0 { 128 } else { y1 };
        let mut c = color as u8;
        let mut t = y;
        while t < y1 {
            let y3 = (t as i32 * S) as i16 as i32;
            for k in 0..S {
                set(y3 + k, c, &mut vm.ui.draw);
            }
            c = !c;
            t += 1;
        }
    }
}

/// cUiDraw VIEW_VALUE
fn view_value(vm: &mut Vm, color: i8, x: i16, y: i16, v: f32, figures: i8, decimals: i8) -> u64 {
    let mut ops = 0u64;
    let font = vm.ui.font;
    let (cw, ch) = {
        let f = vm.ui.fonts.get(font);
        (f.width as i32, f.height as i32)
    };
    let x1 = ((cw + 2) / 3) - 1;
    let y1 = ch / 2;
    let full = cfmt::fixed(v as f64, decimals as i32).into_bytes();
    let mut lng = full.len() as i8 as i32;
    let mut gbuf = full.clone();
    gbuf.truncate(23);
    if lng == 0 {
        return ops;
    }
    let (x, y) = (x as i32, y as i32);
    let (mut text, mut tmp_color) = if gbuf[0] == b'-' {
        lng -= 1;
        (gbuf[1..].to_vec(), color as i32)
    } else {
        (gbuf.clone(), 1 - color as i32)
    };
    let fig = figures as i32;
    let l = |a: i32| a as i16;
    let neg = (1 - color as i32) as i8;
    vm.ui.draw.draw_line(&mut ops, neg, l(x - x1), l(y + y1), l(x + fig * cw), l(y + y1));
    if ch > 12 {
        vm.ui.draw.draw_line(&mut ops, neg, l(x - x1), l(y + y1 - 1), l(x + fig * cw), l(y + y1 - 1));
    }
    if text.contains(&b'n') {
        let dashes = vec![b'-'; fig.clamp(0, 24) as usize];
        ops += draw_text(vm, color, l(x), l(y), font, &dashes);
        log_text(vm, l(x), l(y), color, &dashes);
        return ops;
    }
    let tmp;
    if lng > fig {
        text = vec![b'>'; fig.clamp(0, 24) as usize];
        lng = fig;
        tmp_color = 1 - color as i32;
        tmp = (fig - lng) * cw;
    } else {
        tmp = ((fig - lng + 1) / 2) * cw;
    }
    ops += draw_text(vm, color, l(x + tmp), l(y), font, &text);
    log_text(vm, l(x + tmp), l(y), color, &text);
    let tc = tmp_color as i8;
    vm.ui.draw.draw_line(&mut ops, tc, l(x - x1 + tmp), l(y + y1), l(x + tmp), l(y + y1));
    if ch > 12 {
        vm.ui.draw.draw_line(&mut ops, tc, l(x - x1 + tmp), l(y + y1 - 1), l(x + tmp), l(y + y1 - 1));
    }
    ops
}

#[cfg(test)]
#[allow(clippy::approx_constant)] // 3.14159 is the firmware test value, not PI
mod tests {
    use super::*;

    fn vts(v: f32, f: i8, d: i8) -> String {
        let b = value_to_string(v, f, d);
        String::from_utf8(b[..b.len() - 1].to_vec()).unwrap()
    }

    #[test]
    fn value_to_string_cases() {
        assert_eq!(vts(12.0, -12, 4), "12");
        assert_eq!(vts(3.14159, -12, 4), "3.1416");
        assert_eq!(vts(-5.5, -12, 4), "-5.5");
        assert_eq!(vts(0.0, -12, 4), "0");
        assert_eq!(vts(f32::NAN, -12, 4), "----        ");
        assert_eq!(vts(f32::NAN, 6, 0), "  ----");
        assert_eq!(vts(7.25, 8, 2), "    7.25");
        assert_eq!(vts(100.5, 3, 1), "1"); // truncated "100" loses its zeros, as in the firmware
        assert_eq!(vts(42.0, -5, 0), "42");
        assert_eq!(vts(1e10, -12, 4), "10000000000");
    }

    #[test]
    fn value_draw_text() {
        assert_eq!(draw_value_text(3.14159, 5, 2), b" 3.14");
        assert_eq!(draw_value_text(-2.5, -3, 1), b"-2.5");
        assert_eq!(draw_value_text(123.456, 3, 1), b"123");
        assert_eq!(draw_value_text(f32::NAN, 3, 1), b"---");
    }
}
