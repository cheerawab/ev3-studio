//! Program image, memory model, operand decoding (`PrimParPointer`), scheduler (`mSchedCtrl`),
//! virtual clock and the host API.

use crate::cfmt::GlibcRand;
use crate::devices::{Motors, Sensor, Sound, Ui, LED_GREEN, PS_PER_MS, UI_TICK_MS};
use crate::font;
use crate::lcd::Lcd;
use crate::{BrickButton, MotorState, RunState, SensorKind, SoundEvent, TextEvent, VmConfig, VmError};
use ev3_bytecode::image::parse_header;

/// Instructions per scheduler slice. `DISABLE_PREEMPTED_VM` is defined in lms2012.h, so the
/// firmware uses `PRG_PRIORITY 200` (the 2000-instruction / 2 ms preemption variant is off).
pub(crate) const PRG_PRIORITY: u32 = 200;
pub(crate) const MAX_HANDLES: usize = 250;
pub(crate) const MAX_LABELS: usize = 32;
/// Safety limits of the simulator (not firmware facts).
const MAX_REGION_BYTES: u32 = 16 << 20;
pub(crate) const MAX_ARRAY_BYTES: usize = 64 << 20;
pub(crate) const MAX_DEVICE_BUSY_PS: u64 = 1200 * PS_PER_MS;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ObjStatus {
    Running,
    Waiting,
    Stopped,
    Halted,
}

impl ObjStatus {
    /// Numeric value as in bytecodes.h (OBJSTAT).
    pub(crate) fn code(self) -> i8 {
        match self {
            ObjStatus::Running => 0x10,
            ObjStatus::Waiting => 0x20,
            ObjStatus::Stopped => 0x40,
            ObjStatus::Halted => 0x80u8 as i8,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Obj {
    pub offset: usize,
    pub triggers: u16,
    pub status: ObjStatus,
    pub ip: usize,
    /// `u.CallerId` / `u.TriggerCount` union of the firmware OBJ struct
    pub u: u16,
    pub blocked: bool,
    /// index of the object whose `Local[]` this object uses (BLOCKs use their owner's)
    pub local_idx: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Region {
    Img,
    Glob,
    Loc(u16),
    Arr(u16),
}

/// Result of `PrimParPointer`: a constant held in `VMInstance.Value` or a memory location.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Loc {
    Val(u32),
    Mem(Region, u32),
}

#[derive(Clone, Debug)]
pub(crate) struct Array {
    /// DATA_8 = 0, DATA_16 = 1, DATA_32 = 2, DATA_F = 3
    pub ty: u8,
    pub esize: u32,
    pub elems: i32,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Dispatch {
    NoBreak,
    StopBreak,
    SleepBreak,
    /// BUSYBREAK with the earliest virtual time at which polling again can succeed
    /// (`None` = only other objects or the host can change the condition).
    Busy(Option<u64>),
    Fail(String),
    PrgEnd,
}

#[derive(Debug)]
pub(crate) struct Fault(pub String);
pub(crate) type R<T> = Result<T, Fault>;

pub(crate) fn fault<T>(msg: impl Into<String>) -> R<T> {
    Err(Fault(msg.into()))
}

/// The simulated brick running one program.
pub struct Vm {
    pub(crate) cfg: VmConfig,
    pub(crate) image: Vec<u8>,
    pub(crate) objs: Vec<Obj>,
    pub(crate) globals: Vec<u8>,
    pub(crate) locals: Vec<Vec<u8>>,
    pub(crate) arrays: Vec<Option<Array>>,
    pub(crate) labels: [u32; MAX_LABELS],
    pub(crate) cur: usize,
    pub(crate) ip: usize,
    pub(crate) lctx: usize,
    /// VMInstance.Value
    pub(crate) value: u32,
    /// VMInstance.Handle
    pub(crate) handle: i32,
    pub(crate) priority: u32,
    pub(crate) dispatch: Dispatch,
    pub(crate) now: u64,
    instr_ps: u64,
    pub(crate) extra_ps: u64,
    pub(crate) pixel_ps: f64,
    instructions: u64,
    state: RunState,
    pub(crate) ui: Ui,
    pub(crate) motors: Motors,
    pub(crate) sensors: [Sensor; 4],
    pub(crate) sound: Sound,
    pub(crate) rng: GlibcRand,
    pub(crate) text_log: Vec<TextEvent>,
    pub(crate) sound_log: Vec<SoundEvent>,
    next_ui: u64,
    idle: Vec<Option<Option<u64>>>,
    pub(crate) volume: i8,
    pub(crate) sleep_minutes: i8,
    pub(crate) switch_ps: u64,
}

impl Vm {
    /// Loads an `.rbf` image. Object 1 is started (ProgramReset).
    pub fn new(rbf: &[u8], cfg: VmConfig) -> Result<Vm, VmError> {
        if !(cfg.instructions_per_second.is_finite() && cfg.instructions_per_second > 0.0) {
            return Err(VmError::Config("instructions_per_second must be > 0".into()));
        }
        let info = parse_header(rbf).map_err(|e| VmError::Image(e.to_string()))?;
        if info.objects.is_empty() {
            return Err(VmError::Image("image has no objects".into()));
        }
        if info.objects.len() > 0xFFFE {
            return Err(VmError::Image("too many objects".into()));
        }
        if info.global_bytes > MAX_REGION_BYTES {
            return Err(VmError::Image(format!("{} global bytes is more than the simulator supports", info.global_bytes)));
        }
        let n = info.objects.len();
        let mut objs = Vec::with_capacity(n);
        let mut locals = Vec::with_capacity(n);
        for (i, h) in info.objects.iter().enumerate() {
            if h.local_bytes > MAX_REGION_BYTES {
                return Err(VmError::Image(format!("object {} has {} local bytes", i + 1, h.local_bytes)));
            }
            if h.owner as usize > n {
                return Err(VmError::Image(format!("object {} has invalid owner {}", i + 1, h.owner)));
            }
            locals.push(vec![0u8; h.local_bytes as usize]);
            let status = if h.triggers != 0 || i > 0 { ObjStatus::Stopped } else { ObjStatus::Running };
            objs.push(Obj {
                offset: h.offset as usize,
                triggers: h.triggers,
                status,
                ip: h.offset as usize,
                u: h.triggers,
                blocked: false,
                local_idx: if h.owner != 0 { h.owner as usize - 1 } else { i },
            });
        }
        let fonts = match (&cfg.font_bmps, &cfg.font_dir) {
            (Some(b), _) => font::load_bytes(b).map_err(VmError::Font)?,
            (None, Some(d)) => font::load_dir(d).map_err(VmError::Font)?,
            (None, None) => font::fallback(),
        };
        let instr_ps = ((1e12 / cfg.instructions_per_second).round() as u64).max(1);
        let pixel_ps = (cfg.draw_cost_per_pixel.max(0.0)) * instr_ps as f64;
        let switch_ps = (cfg.sensor_mode_switch_s.max(0.0) * 1e12).round() as u64;
        let mut vm = Vm {
            image: rbf.to_vec(),
            globals: vec![0; info.global_bytes as usize],
            locals,
            arrays: vec![None; MAX_HANDLES],
            labels: [0; MAX_LABELS],
            cur: 0,
            ip: objs[0].ip,
            lctx: 0,
            value: 0,
            handle: -1,
            priority: 0,
            dispatch: Dispatch::NoBreak,
            now: 0,
            instr_ps,
            extra_ps: 0,
            pixel_ps,
            instructions: 0,
            state: RunState::Running,
            ui: Ui::new(fonts, cfg.run_screen, &cfg.program_name),
            motors: Motors::new(cfg.motor_types, cfg.motor_load),
            sensors: [Sensor::new(), Sensor::new(), Sensor::new(), Sensor::new()],
            sound: Sound::default(),
            rng: GlibcRand::new(cfg.seed as u32),
            text_log: Vec::new(),
            sound_log: Vec::new(),
            next_ui: UI_TICK_MS as u64 * PS_PER_MS,
            idle: vec![None; n],
            volume: 100,
            sleep_minutes: 30,
            switch_ps,
            objs,
            cfg,
        };
        vm.scan_labels(&info);
        Ok(vm)
    }

    /// Old-style label numbers (`LABEL` opcode) as the firmware validator records them.
    fn scan_labels(&mut self, info: &ev3_bytecode::image::ImageInfo) {
        let mut starts: Vec<usize> = info.objects.iter().map(|o| o.offset as usize).collect();
        starts.push(self.image.len());
        for h in &info.objects {
            let mut p = h.offset as usize;
            let end = starts.iter().copied().filter(|&s| s > p).min().unwrap_or(self.image.len());
            if h.is_subcall() && p < self.image.len() {
                let cnt = self.image[p] as usize;
                p += 1;
                for _ in 0..cnt {
                    let t = self.image.get(p).copied().unwrap_or(0);
                    p += if t & 0x07 == 0x04 { 2 } else { 1 };
                }
            }
            while p < end {
                match ev3_bytecode::disasm::decode_instr(&self.image, p) {
                    Ok(ins) => {
                        if ins.opcode == ev3_bytecode::op::LABEL {
                            if let Some((_, d)) = ins.operands.first() {
                                if let Some(v) = d.const_value() {
                                    if (0..MAX_LABELS as i32).contains(&v) {
                                        self.labels[v as usize] = (p + ins.len) as u32;
                                    }
                                }
                            }
                        }
                        p += ins.len.max(1);
                    }
                    Err(_) => break,
                }
            }
        }
    }

    // ------------------------------------------------------------------------------ memory

    pub(crate) fn region(&self, r: Region) -> &[u8] {
        match r {
            Region::Img => &self.image,
            Region::Glob => &self.globals,
            Region::Loc(o) => self.locals.get(o as usize).map(|v| &v[..]).unwrap_or(&[]),
            Region::Arr(h) => self.arrays.get(h as usize).and_then(|a| a.as_ref()).map(|a| &a.data[..]).unwrap_or(&[]),
        }
    }

    fn region_mut(&mut self, r: Region) -> Option<&mut [u8]> {
        match r {
            Region::Img => Some(&mut self.image),
            Region::Glob => Some(&mut self.globals),
            Region::Loc(o) => self.locals.get_mut(o as usize).map(|v| &mut v[..]),
            Region::Arr(h) => self.arrays.get_mut(h as usize).and_then(|a| a.as_mut()).map(|a| &mut a.data[..]),
        }
    }

    fn region_name(r: Region) -> String {
        match r {
            Region::Img => "program image".into(),
            Region::Glob => "global variables".into(),
            Region::Loc(o) => format!("locals of object {}", o + 1),
            Region::Arr(h) => format!("array handle {h}"),
        }
    }

    pub(crate) fn rd_bytes<const N: usize>(&self, l: Loc) -> R<[u8; N]> {
        let mut out = [0u8; N];
        match l {
            Loc::Val(v) => {
                let b = v.to_le_bytes();
                for (i, o) in out.iter_mut().enumerate() {
                    *o = b.get(i).copied().unwrap_or(0);
                }
            }
            Loc::Mem(r, off) => {
                let s = self.region(r);
                let off = off as usize;
                match s.get(off..off + N) {
                    Some(b) => out.copy_from_slice(b),
                    None => return fault(format!("read of {N} bytes at offset {off} outside the {} ({} bytes)", Self::region_name(r), s.len())),
                }
            }
        }
        Ok(out)
    }

    pub(crate) fn wr_bytes(&mut self, l: Loc, b: &[u8]) -> R<()> {
        match l {
            Loc::Val(_) => Ok(()),
            Loc::Mem(r, off) => {
                let off = off as usize;
                let name = Self::region_name(r);
                match self.region_mut(r) {
                    Some(s) => {
                        let len = s.len();
                        match s.get_mut(off..off + b.len()) {
                            Some(d) => {
                                d.copy_from_slice(b);
                                Ok(())
                            }
                            None => fault(format!("write of {} bytes at offset {off} outside the {name} ({len} bytes)", b.len())),
                        }
                    }
                    None => fault(format!("write to the freed {name}")),
                }
            }
        }
    }

    pub(crate) fn ld8(&self, l: Loc) -> R<i8> {
        Ok(self.rd_bytes::<1>(l)?[0] as i8)
    }
    pub(crate) fn ld16(&self, l: Loc) -> R<i16> {
        Ok(i16::from_le_bytes(self.rd_bytes::<2>(l)?))
    }
    pub(crate) fn ld32(&self, l: Loc) -> R<i32> {
        Ok(i32::from_le_bytes(self.rd_bytes::<4>(l)?))
    }
    pub(crate) fn ldf(&self, l: Loc) -> R<f32> {
        Ok(f32::from_le_bytes(self.rd_bytes::<4>(l)?))
    }
    pub(crate) fn st8(&mut self, l: Loc, v: i8) -> R<()> {
        self.wr_bytes(l, &[v as u8])
    }
    pub(crate) fn st16(&mut self, l: Loc, v: i16) -> R<()> {
        self.wr_bytes(l, &v.to_le_bytes())
    }
    pub(crate) fn st32(&mut self, l: Loc, v: i32) -> R<()> {
        self.wr_bytes(l, &v.to_le_bytes())
    }
    pub(crate) fn stf(&mut self, l: Loc, v: f32) -> R<()> {
        self.wr_bytes(l, &v.to_le_bytes())
    }

    /// Zero-terminated string at `l` (the end of a memory region also terminates it).
    pub(crate) fn cstr(&self, l: Loc) -> Vec<u8> {
        match l {
            Loc::Val(v) => v.to_le_bytes().iter().copied().take_while(|&b| b != 0).collect(),
            Loc::Mem(r, off) => {
                let s = self.region(r);
                let off = (off as usize).min(s.len());
                s[off..].iter().copied().take_while(|&b| b != 0).collect()
            }
        }
    }

    pub(crate) fn loc_add(&self, l: Loc, d: i64) -> R<Loc> {
        match l {
            Loc::Val(v) => Ok(Loc::Val(if (0..4).contains(&d) { v >> (8 * d) } else { 0 })),
            Loc::Mem(r, off) => {
                let n = off as i64 + d;
                if n < 0 || n > u32::MAX as i64 {
                    return fault(format!("pointer offset {n} outside the {}", Self::region_name(r)));
                }
                Ok(Loc::Mem(r, n as u32))
            }
        }
    }

    // ------------------------------------------------------------------- operand decoding

    pub(crate) fn fetch(&mut self) -> R<u8> {
        match self.image.get(self.ip) {
            Some(&b) => {
                self.ip += 1;
                Ok(b)
            }
            None => fault(format!("instruction pointer {} outside the image", self.ip)),
        }
    }

    fn fetch_n(&mut self, n: usize) -> R<u32> {
        let mut v = 0u32;
        for k in 0..n {
            v |= (self.fetch()? as u32) << (8 * k);
        }
        Ok(v)
    }

    /// Array data of a handle (cMemoryArraryPointer); `None` when the handle is not an array.
    pub(crate) fn array(&self, h: i32) -> Option<&Array> {
        if h < 0 {
            return None;
        }
        self.arrays.get(h as usize).and_then(|a| a.as_ref())
    }

    /// PrimParPointer
    pub(crate) fn par(&mut self) -> R<Loc> {
        let d = self.fetch()?;
        self.handle = -1;
        if d & 0x80 != 0 {
            let mut res;
            if d & 0x40 != 0 {
                match d & 0x07 {
                    1 => self.value = self.fetch_n(1)?,
                    2 => self.value = self.fetch_n(2)?,
                    3 => self.value = self.fetch_n(4)?,
                    _ => {}
                }
                res = if d & 0x20 != 0 { Loc::Mem(Region::Glob, self.value) } else { Loc::Mem(Region::Loc(self.lctx as u16), self.value) };
            } else if d & 0x20 != 0 {
                // label
                self.value = self.fetch_n(1)?;
                if self.value > 0 && (self.value as usize) < MAX_LABELS {
                    self.value = self.labels[self.value as usize].wrapping_sub(self.ip as u32);
                }
                res = Loc::Val(self.value);
            } else {
                match d & 0x07 {
                    0 | 4 => {
                        let start = self.ip;
                        while self.fetch()? != 0 {}
                        res = Loc::Mem(Region::Img, start as u32);
                    }
                    1 => {
                        let v = self.fetch_n(1)?;
                        self.value = if v & 0x80 != 0 { v | 0xFFFF_FF00 } else { v };
                        res = Loc::Val(self.value);
                    }
                    2 => {
                        let v = self.fetch_n(2)?;
                        self.value = if v & 0x8000 != 0 { v | 0xFFFF_0000 } else { v };
                        res = Loc::Val(self.value);
                    }
                    3 => {
                        self.value = self.fetch_n(4)?;
                        res = Loc::Val(self.value);
                    }
                    _ => res = Loc::Val(self.value),
                }
            }
            if d & 0x10 != 0 {
                let h = self.ld16(res)? as i32;
                self.handle = h;
                if self.array(h).is_some() {
                    res = Loc::Mem(Region::Arr(h as u16), 0);
                }
            } else if d & 0x08 != 0 {
                let a = self.ld32(res)? as u32;
                self.value = a;
                res = self.vaddr(a)?;
            }
            Ok(res)
        } else if d & 0x40 != 0 {
            self.value = (d & 0x1F) as u32;
            Ok(if d & 0x20 != 0 { Loc::Mem(Region::Glob, self.value) } else { Loc::Mem(Region::Loc(self.lctx as u16), self.value) })
        } else {
            let mut v = (d & 0x3F) as u32;
            if d & 0x20 != 0 {
                v |= !0x3Fu32;
            }
            self.value = v;
            Ok(Loc::Val(v))
        }
    }

    /// PrimParAdvance
    pub(crate) fn advance(&mut self) -> R<()> {
        let d = self.fetch()?;
        if d & 0x80 != 0 {
            if d & 0x40 != 0 {
                match d & 0x07 {
                    1 => self.ip += 1,
                    2 => self.ip += 2,
                    3 => self.ip += 4,
                    _ => {}
                }
            } else if d & 0x20 != 0 {
                self.ip += 1;
            } else {
                match d & 0x07 {
                    0 | 4 => while self.fetch()? != 0 {},
                    1 => self.ip += 1,
                    2 => self.ip += 2,
                    3 => self.ip += 4,
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Virtual address space for `&` operands: globals 0x1000_0000+, image 0x2000_0000+,
    /// locals 0x3000_0000 + (object << 20), arrays 0x4000_0000 + (handle << 22). No opcode the
    /// simulator implements produces addresses, but the encoding is decoded exactly.
    fn vaddr(&self, a: u32) -> R<Loc> {
        let l = match a {
            0x1000_0000..=0x1FFF_FFFF => Loc::Mem(Region::Glob, a - 0x1000_0000),
            0x2000_0000..=0x2FFF_FFFF => Loc::Mem(Region::Img, a - 0x2000_0000),
            0x3000_0000..=0x3FFF_FFFF => Loc::Mem(Region::Loc(((a - 0x3000_0000) >> 20) as u16), (a - 0x3000_0000) & 0xF_FFFF),
            0x4000_0000..=0x7FFF_FFFF => Loc::Mem(Region::Arr(((a - 0x4000_0000) >> 22) as u16), (a - 0x4000_0000) & 0x3F_FFFF),
            _ => return fault(format!("address operand 0x{a:08X} does not point into program memory")),
        };
        Ok(l)
    }

    pub(crate) fn rd8(&mut self) -> R<i8> {
        let l = self.par()?;
        self.ld8(l)
    }
    pub(crate) fn rd16(&mut self) -> R<i16> {
        let l = self.par()?;
        self.ld16(l)
    }
    pub(crate) fn rd32(&mut self) -> R<i32> {
        let l = self.par()?;
        self.ld32(l)
    }
    pub(crate) fn rdf(&mut self) -> R<f32> {
        let l = self.par()?;
        self.ldf(l)
    }
    pub(crate) fn wr8(&mut self, v: i8) -> R<()> {
        let l = self.par()?;
        self.st8(l, v)
    }
    pub(crate) fn wr16(&mut self, v: i16) -> R<()> {
        let l = self.par()?;
        self.st16(l, v)
    }
    pub(crate) fn wr32(&mut self, v: i32) -> R<()> {
        let l = self.par()?;
        self.st32(l, v)
    }
    pub(crate) fn wrf(&mut self, v: f32) -> R<()> {
        let l = self.par()?;
        self.stf(l, v)
    }

    /// SetDispatchStatus
    pub(crate) fn set_dispatch(&mut self, d: Dispatch) {
        if d != Dispatch::NoBreak {
            self.priority = 0;
        }
        self.dispatch = d;
    }

    /// Rewind to the opcode at `pos` and BUSYBREAK.
    pub(crate) fn busy(&mut self, pos: usize, wake: Option<u64>) {
        self.ip = pos;
        self.set_dispatch(Dispatch::Busy(wake));
    }

    // -------------------------------------------------------------------------- clock

    /// Brick wall clock in µs (cTimerGetuS before truncation).
    pub(crate) fn wall_us(&self) -> u64 {
        self.cfg.clock_base_us + self.now / 1_000_000
    }

    /// cTimerGetmS
    pub(crate) fn wall_ms(&self) -> u32 {
        (self.wall_us() / 1000) as u32
    }

    /// First virtual time (ps) at which `cTimerGetmS() >= ms`.
    pub(crate) fn ps_at_wall_ms(&self, ms: u32) -> u64 {
        let base = self.cfg.clock_base_us;
        // smallest wall_us >= ms*1000 (taking the 32-bit wrap of the current epoch into account)
        let cur = self.wall_us() / 1000;
        let epoch = cur & !0xFFFF_FFFFu64;
        let mut target_ms = epoch | ms as u64;
        if target_ms < cur {
            target_ms += 1 << 32;
        }
        let us = target_ms * 1000;
        us.saturating_sub(base).saturating_mul(1_000_000)
    }

    pub(crate) fn add_pixel_cost(&mut self, pixels: u64) {
        self.extra_ps += (pixels as f64 * self.pixel_ps).round() as u64;
    }

    // ---------------------------------------------------------------------- scheduler

    /// Runs the program until the virtual clock reaches `t` seconds (a scheduler slice in
    /// progress is completed, so the clock may pass `t` by up to 200 instructions).
    pub fn run_until(&mut self, t: f64) -> RunState {
        let target = if t.is_finite() && t > 0.0 { (t * 1e12).round().min(u64::MAX as f64 / 2.0) as u64 } else { 0 };
        while self.state == RunState::Running && self.now < target {
            if self.all_idle() {
                let wake = self
                    .objs
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| o.status == ObjStatus::Running)
                    .filter_map(|(i, _)| self.idle[i].flatten())
                    .min()
                    .unwrap_or(target);
                let to = wake.min(target).max(self.now + 1);
                self.now = to;
                self.advance_devices();
                if to >= wake {
                    self.clear_idle();
                }
                continue;
            }
            self.run_slice();
            if self.state != RunState::Running {
                break;
            }
            self.advance_devices();
            if self.state == RunState::Running {
                self.schedule_next();
            }
        }
        self.state.clone()
    }

    /// `run_until(time() + dt)`.
    pub fn run_for(&mut self, dt: f64) -> RunState {
        self.run_until(self.time() + dt.max(0.0))
    }

    fn all_idle(&self) -> bool {
        let mut any = false;
        for (i, o) in self.objs.iter().enumerate() {
            if o.status == ObjStatus::Running {
                any = true;
                if self.idle[i].is_none() {
                    return false;
                }
            }
        }
        any
    }

    pub(crate) fn clear_idle(&mut self) {
        self.idle.iter_mut().for_each(|x| *x = None);
    }

    /// One mSchedCtrl round: ObjectInit, up to PRG_PRIORITY instructions, ObjectExit.
    fn run_slice(&mut self) {
        let start = self.cur;
        if self.objs[self.cur].status != ObjStatus::Running {
            return;
        }
        self.ip = self.objs[self.cur].ip;
        self.lctx = self.objs[self.cur].local_idx;
        self.priority = PRG_PRIORITY;
        self.dispatch = Dispatch::NoBreak;
        let mut executed = 0u32;
        while self.priority > 0 {
            self.priority -= 1;
            let pos = self.ip;
            self.extra_ps = 0;
            let r = crate::ops::exec(self);
            executed += 1;
            self.instructions += 1;
            self.now += self.instr_ps + self.extra_ps;
            if let Err(Fault(msg)) = r {
                let op = self.image.get(pos).copied().unwrap_or(0);
                let name = ev3_bytecode::opcodes::op_def(op).map(|d| d.name).unwrap_or("?");
                self.end(RunState::Error(format!("{msg} (object {}, offset {pos} = 0x{pos:04X}, opcode 0x{op:02X} {name})", self.cur + 1)));
                return;
            }
            if self.dispatch == Dispatch::PrgEnd {
                self.end(RunState::Finished);
                return;
            }
        }
        if let Dispatch::Fail(msg) = &self.dispatch {
            let msg = format!("program stopped by the firmware (FAIL BREAK): {msg} (object {}, before offset {})", self.cur + 1, self.ip);
            self.end(RunState::Error(msg));
            return;
        }
        // ObjectExit
        if self.objs[self.cur].status == ObjStatus::Running {
            self.objs[self.cur].ip = self.ip;
        }
        match self.dispatch {
            Dispatch::Busy(w) if executed == 1 => self.idle[start] = Some(w),
            _ => self.clear_idle(),
        }
    }

    /// ObjectExec: next RUNNING object after the current one (round robin).
    fn schedule_next(&mut self) {
        let n = self.objs.len();
        let mut id = self.cur;
        for _ in 0..n {
            id = (id + 1) % n;
            if self.objs[id].status == ObjStatus::Running {
                self.cur = id;
                return;
            }
        }
        self.end(RunState::Finished);
    }

    /// Device updates for all 10 ms UI ticks (cUiUpdate, BACK-button check of the UI program)
    /// and the motor physics up to `now`.
    fn advance_devices(&mut self) {
        while self.next_ui <= self.now && self.state == RunState::Running {
            let t = self.next_ui;
            self.motors.sync(t);
            self.ui.tick();
            self.next_ui += UI_TICK_MS as u64 * PS_PER_MS;
            if self.cfg.back_button_stops && self.ui.back_abort() {
                self.end(RunState::Finished);
            }
        }
        self.motors.sync(self.now);
    }

    /// ProgramEnd + what the UI program does when the user program stopped
    /// (INPUT_DEVICE(STOP_ALL) -> all motors coast, UI_BUTTON(FLUSH), LED green).
    pub(crate) fn end(&mut self, st: RunState) {
        if self.state != RunState::Running {
            return;
        }
        self.state = st;
        self.motors.sync(self.now);
        self.motors.prg_stop();
        self.sound.until = None;
        self.ui.flush();
        self.ui.led = LED_GREEN;
        for o in self.objs.iter_mut() {
            o.status = ObjStatus::Stopped;
        }
    }

    // ----------------------------------------------------------------------- host API

    /// Virtual time in seconds since program start.
    pub fn time(&self) -> f64 {
        self.now as f64 / 1e12
    }

    pub fn state(&self) -> RunState {
        self.state.clone()
    }

    /// Executed bytecode instructions (polling while every thread waits is skipped by the clock
    /// jump and not counted).
    pub fn instructions(&self) -> u64 {
        self.instructions
    }

    /// Presses or releases a brick button (seen by the program at the next 10 ms UI tick).
    pub fn set_button(&mut self, b: BrickButton, pressed: bool) {
        self.ui.hw_pressed[b.real_index()] = pressed;
        self.clear_idle();
    }

    /// Attaches a sensor to input port 1..4 (mode 0, values kept).
    pub fn set_sensor(&mut self, port: u8, kind: SensorKind) {
        if let Some(s) = port.checked_sub(1).and_then(|p| self.sensors.get_mut(p as usize)) {
            if s.kind != kind {
                s.kind = kind;
                s.mode = 0;
                s.busy_until = 0;
            }
        }
        self.clear_idle();
    }

    /// Sets the SI value of `mode` (data set 0) on input port 1..4. For the gyro, mode 0 is the
    /// physical angle (the program sees it relative to the last mode change).
    pub fn set_sensor_value(&mut self, port: u8, mode: u8, value: f32) {
        self.set_sensor_values(port, mode, &[value]);
    }

    /// Sets several data sets of `mode` (e.g. RGB) on input port 1..4.
    pub fn set_sensor_values(&mut self, port: u8, mode: u8, values: &[f32]) {
        if let Some(s) = port.checked_sub(1).and_then(|p| self.sensors.get_mut(p as usize)) {
            for (i, v) in values.iter().enumerate() {
                s.set_value(mode as usize, i, *v);
            }
        }
        self.clear_idle();
    }

    /// Convenience: EV3 touch sensor on port 1..4, pressed or released.
    pub fn set_touch(&mut self, port: u8, pressed: bool) {
        self.set_sensor(port, SensorKind::Touch);
        self.set_sensor_value(port, 0, if pressed { 1.0 } else { 0.0 });
    }

    /// Turns motor 0..3 (A..D) to an absolute position by hand (the tacho counters follow).
    pub fn set_motor_position(&mut self, port: u8, degrees: f64) {
        self.motors.sync(self.now);
        if let Some(m) = self.motors.m.get_mut(port as usize) {
            if degrees.is_finite() {
                m.pos = degrees;
            }
        }
        self.clear_idle();
    }

    /// Holds motor 0..3 by hand: the physics does not move it while held.
    pub fn hold_motor(&mut self, port: u8, held: bool) {
        self.motors.sync(self.now);
        if let Some(m) = self.motors.m.get_mut(port as usize) {
            m.held = held;
        }
        self.clear_idle();
    }

    /// "Reset state": puts the simulated hardware back into its start state, as if the robot was
    /// picked up and put back – every motor at 0° with tacho counters 0, stopped (a running
    /// motor command is cancelled; a program waiting in OUTPUT_READY goes on), not held; every
    /// sensor value 0 (touch released, bump count 0, gyro angle and rate 0); brick buttons
    /// released; status light default (green pulse while running, green after the end).
    ///
    /// The program itself is not touched: it keeps running with its variables, timers, virtual
    /// clock, LCD contents, sound, sensor kinds/modes and motor settings (polarity, last
    /// SPEED/POWER value).
    pub fn reset_devices(&mut self) {
        self.motors.sync(self.now);
        for i in 0..self.motors.m.len() {
            self.motors.reset_hw(i);
        }
        for s in self.sensors.iter_mut() {
            s.reset_hw();
        }
        self.ui.reset_hw(self.state == RunState::Running);
        self.clear_idle();
    }

    /// [`Vm::reset_devices`] for motor 0..3 (A..D) only.
    pub fn reset_motor(&mut self, port: u8) {
        self.motors.sync(self.now);
        self.motors.reset_hw(port as usize);
        self.clear_idle();
    }

    /// [`Vm::reset_devices`] for the sensor on input port 1..4 only.
    pub fn reset_sensor(&mut self, port: u8) {
        if let Some(s) = port.checked_sub(1).and_then(|p| self.sensors.get_mut(p as usize)) {
            s.reset_hw();
        }
        self.clear_idle();
    }

    /// The displayed LCD (after the 10 frames/s push).
    pub fn lcd(&self) -> &Lcd {
        &self.ui.shown
    }

    /// The buffer the program draws into.
    pub fn draw_buffer(&self) -> &Lcd {
        &self.ui.draw
    }

    pub fn text_log(&self) -> &[TextEvent] {
        &self.text_log
    }

    pub fn sound_log(&self) -> &[SoundEvent] {
        &self.sound_log
    }

    /// State of motor 0..3 (A..D); out of range = a stopped motor at 0.
    pub fn motor(&self, port: u8) -> MotorState {
        match self.motors.m.get(port as usize) {
            Some(m) => m.state(),
            None => MotorState { degrees: 0.0, speed: 0.0, power: 0.0, running: false, busy: false, count: 0 },
        }
    }

    /// Brick LED pattern (bytecodes.h LED_BLACK=0 .. LED_ORANGE_PULSE=9).
    pub fn led(&self) -> u8 {
        self.ui.led
    }

    pub fn globals(&self) -> &[u8] {
        &self.globals
    }

    /// DATAF global at byte offset `off` (NaN when out of range).
    pub fn global_f32(&self, off: u32) -> f32 {
        self.ldf(Loc::Mem(Region::Glob, off)).unwrap_or(f32::NAN)
    }
    /// DATA8 global (0 when out of range).
    pub fn global_i8(&self, off: u32) -> i8 {
        self.ld8(Loc::Mem(Region::Glob, off)).unwrap_or(0)
    }
    /// DATA16 global (0 when out of range).
    pub fn global_i16(&self, off: u32) -> i16 {
        self.ld16(Loc::Mem(Region::Glob, off)).unwrap_or(0)
    }
    /// DATA32 global (0 when out of range).
    pub fn global_i32(&self, off: u32) -> i32 {
        self.ld32(Loc::Mem(Region::Glob, off)).unwrap_or(0)
    }
    /// Zero-terminated string global.
    pub fn global_str(&self, off: u32) -> String {
        String::from_utf8_lossy(&self.cstr(Loc::Mem(Region::Glob, off))).into_owned()
    }

    /// Elements of a DATAF array handle (`None` when the handle is not a float array).
    pub fn array_f32(&self, handle: i16) -> Option<Vec<f32>> {
        let a = self.array(handle as i32)?;
        if a.ty != 3 {
            return None;
        }
        Some(a.data.as_chunks::<4>().0.iter().take(a.elems.max(0) as usize).map(|c| f32::from_le_bytes(*c)).collect())
    }

    /// Writes a DATAF global (for tests and replays that hand values to a running program).
    /// `false` when the offset is out of range.
    pub fn set_global_f32(&mut self, off: u32, v: f32) -> bool {
        self.stf(Loc::Mem(Region::Glob, off), v).is_ok()
    }

    /// Replaces the elements of a DATAF array handle (the array gets the new length).
    /// `false` when the handle is not a float array.
    pub fn set_array_f32(&mut self, handle: i16, values: &[f32]) -> bool {
        let Some(Some(a)) = (handle >= 0).then(|| self.arrays.get_mut(handle as usize)).flatten() else {
            return false;
        };
        if a.ty != 3 {
            return false;
        }
        a.elems = values.len() as i32;
        a.data = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        true
    }

    /// Number of 10 frames/s pushes that changed the displayed LCD.
    pub fn lcd_pushes(&self) -> u64 {
        self.ui.pushes
    }
}
