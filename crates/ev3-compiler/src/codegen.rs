//! Code generation.

use crate::{CompileOptions, Compiled, Symbol, TEXT_SIZE};
use ev3_bytecode::opcodes::enum_value;
use ev3_bytecode::{op, sub, Code, Image, Label, Object, ObjectKind, Operand};
use ev3_glyphs::LINE_HEIGHT;
use ev3_ir::text::{has_glyph_chars, text_parts, text_plan, TextPart, TextPlan};
use ev3_ir::visit::walk_stmts;
use ev3_ir::*;
use std::cell::RefCell;
use std::collections::HashMap;

use Operand::{Float, Int, Str};

fn ev(name: &str) -> i32 {
    enum_value(name).unwrap_or_else(|| panic!("enum {name}"))
}

/// Constant folding for numbers (literals, negation, arithmetic of constants).
pub fn const_num(e: &Expr) -> Option<f64> {
    match &e.kind {
        ExprKind::Number(v) => Some(*v),
        ExprKind::Unary { op: UnOp::Neg, arg } => const_num(arg).map(|v| -v),
        ExprKind::Binary { op, lhs, rhs } => {
            let (a, b) = (const_num(lhs)?, const_num(rhs)?);
            match op {
                BinOp::Add => Some(a + b),
                BinOp::Sub => Some(a - b),
                BinOp::Mul => Some(a * b),
                BinOp::Div if b != 0.0 => Some(a / b),
                _ => None,
            }
        }
        _ => None,
    }
}

struct Globals {
    next: u32,
}
impl Globals {
    fn alloc(&mut self, size: u32, align: u32) -> u32 {
        self.next = self.next.div_ceil(align) * align;
        let o = self.next;
        self.next += size;
        o
    }
}

/// Objects the compiler adds for text the brick fonts cannot show (see `ev3_ir::text`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Extra {
    /// `GLYPH(fg, bg, x, y)`: draws one character; `'\0'` = the box for a missing glyph.
    /// The second field is the scale (1, or 2 with the large font).
    Glyph(char, u8),
    /// `TEXT(fg, bg, font, dy, x, y, text)`: draws a text held in a variable (scale 1 or 2).
    TextRoutine(u8),
}

/// Brick-font text in a line that also has glyphs is moved down by this many pixels, per font
/// (0 normal, 1 bold, 2 large), so the letters sit in the middle of the 11 (22) pixel glyphs.
const ASCII_DY: [i32; 3] = [1, 1, 3];

/// Glyph scale that goes with a brick font.
fn glyph_scale(font: u8) -> u8 {
    if font == 2 {
        2
    } else {
        1
    }
}

/// Character width of a brick font.
fn cell_width(scale: u8) -> i32 {
    8 * scale as i32
}

struct Ctx<'a> {
    prog: &'a Program,
    vars: HashMap<String, (Type, u32)>,
    timers: HashMap<u8, u32>,
    /// function name -> (object id, param types)
    funcs: HashMap<String, (u32, Vec<Type>)>,
    draws: HashMap<String, bool>,
    opts: &'a CompileOptions,
    plan: TextPlan,
    /// Added objects in creation order; their ids follow the user blocks.
    extras: RefCell<Vec<Extra>>,
    first_extra: u32,
}

impl Ctx<'_> {
    /// Object id of an added object (created on first use).
    fn extra(&self, e: Extra) -> u32 {
        let mut v = self.extras.borrow_mut();
        let i = v.iter().position(|x| *x == e).unwrap_or_else(|| {
            v.push(e);
            v.len() - 1
        });
        self.first_extra + i as u32
    }

    fn glyph(&self, c: char, scale: u8) -> u32 {
        self.extra(Extra::Glyph(if ev3_glyphs::has_glyph(c) { c } else { '\0' }, scale))
    }
}

struct LoopCx {
    end: Label,
    break_dirty: bool,
}

struct Fx<'a, 'b> {
    cx: &'b Ctx<'a>,
    func: Option<&'a Function>,
    code: Code,
    next_local: u32,
    max_local: u32,
    params: HashMap<String, (Type, u32)>,
    loops: Vec<LoopCx>,
    dirty: bool,
}

fn align_of(size: u32) -> u32 {
    match size {
        2 => 2,
        4 => 4,
        _ => 1,
    }
}

impl<'a, 'b> Fx<'a, 'b> {
    fn new(cx: &'b Ctx<'a>) -> Self {
        Fx { cx, func: None, code: Code::new(cx.opts.str_prefix), next_local: 0, max_local: 0, params: HashMap::new(), loops: vec![], dirty: false }
    }

    fn scope(&self) -> Scope<'a> {
        match self.func {
            Some(f) => Scope::with_params(self.cx.prog, f),
            None => Scope::new(self.cx.prog),
        }
    }

    // ---------------------------------------------------------------- locals
    fn alloc(&mut self, size: u32) -> u32 {
        let a = align_of(size);
        self.next_local = self.next_local.div_ceil(a) * a;
        let o = self.next_local;
        self.next_local += size;
        self.max_local = self.max_local.max(self.next_local);
        o
    }
    fn tmp_f(&mut self) -> Operand {
        Operand::Local(self.alloc(4))
    }
    fn tmp32(&mut self) -> Operand {
        Operand::Local(self.alloc(4))
    }
    fn tmp16(&mut self) -> Operand {
        Operand::Local(self.alloc(2))
    }
    fn tmp8(&mut self) -> Operand {
        Operand::Local(self.alloc(1))
    }
    fn tmp_s(&mut self) -> Operand {
        Operand::Local(self.alloc(TEXT_SIZE))
    }
    fn mark(&self) -> u32 {
        self.next_local
    }
    fn release(&mut self, m: u32) {
        self.next_local = m;
    }

    fn e(&mut self, opcode: u8, args: &[Operand]) {
        self.code.emit(opcode, args);
    }
    fn label(&mut self) -> Label {
        self.code.new_label()
    }
    fn place(&mut self, l: Label) {
        self.code.place(l)
    }

    fn var(&self, name: &str) -> (Type, Operand) {
        if let Some((t, o)) = self.params.get(name) {
            return (*t, Operand::Local(*o));
        }
        let (t, o) = self.cx.vars[name];
        (t, Operand::Global(o))
    }

    // ---------------------------------------------------------------- display sync
    fn update(&mut self) {
        self.e(op::UI_DRAW, &[Int(sub::ui_draw::UPDATE as i32)]);
        self.dirty = false;
    }
    /// Emits UPDATE when the screen may have changed since the last one.
    fn sync(&mut self) {
        if self.dirty {
            self.update();
        }
    }

    // ---------------------------------------------------------------- numbers
    fn num(&mut self, e: &Expr) -> Operand {
        self.num_to(e, None)
    }

    /// Evaluates a number. `dest` is only written by a single final instruction, so it may
    /// alias an operand.
    fn num_to(&mut self, e: &Expr, dest: Option<Operand>) -> Operand {
        if let Some(c) = const_num(e) {
            return self.mv_f(Float(c as f32), dest);
        }
        match &e.kind {
            ExprKind::Var(v) => {
                let (_, o) = self.var(v);
                self.mv_f(o, dest)
            }
            ExprKind::Index { var, index } => {
                let (_, h) = self.var(var);
                let i = self.i32_of(index);
                let d = dest.unwrap_or_else(|| self.tmp_f());
                self.e(op::ARRAY_READ, &[h, i, d.clone()]);
                d
            }
            ExprKind::Length { var } => {
                let (_, h) = self.var(var);
                let n = self.tmp32();
                self.e(op::ARRAY, &[Int(sub::array::SIZE as i32), h, n.clone()]);
                let d = dest.unwrap_or_else(|| self.tmp_f());
                self.e(op::MOVE32_F, &[n, d.clone()]);
                d
            }
            ExprKind::Unary { op: UnOp::Neg, arg } => {
                let a = self.num(arg);
                let d = dest.unwrap_or_else(|| self.tmp_f());
                self.e(op::MATH, &[Int(sub::math::NEGATE as i32), a, d.clone()]);
                d
            }
            ExprKind::Binary { op: bop, lhs, rhs } => {
                let a = self.num(lhs);
                let b = self.num(rhs);
                let d = dest.unwrap_or_else(|| self.tmp_f());
                match bop {
                    BinOp::Add => self.e(op::ADDF, &[a, b, d.clone()]),
                    BinOp::Sub => self.e(op::SUBF, &[a, b, d.clone()]),
                    BinOp::Mul => self.e(op::MULF, &[a, b, d.clone()]),
                    BinOp::Div => self.e(op::DIVF, &[a, b, d.clone()]),
                    BinOp::Mod => self.e(op::MATH, &[Int(sub::math::MOD as i32), a, b, d.clone()]),
                    BinOp::Pow => self.e(op::MATH, &[Int(sub::math::POW as i32), a, b, d.clone()]),
                    _ => unreachable!("non-numeric operator in number context"),
                }
                d
            }
            ExprKind::Func { func, args } => {
                let r = self.func(*func, args);
                self.mv_f(r, dest)
            }
            ExprKind::Sensor(s) => {
                let r = self.sensor_num(s);
                self.mv_f(r, dest)
            }
            _ => unreachable!("not a number expression (checked)"),
        }
    }

    fn mv_f(&mut self, src: Operand, dest: Option<Operand>) -> Operand {
        match dest {
            Some(d) => {
                if d != src {
                    self.e(op::MOVEF_F, &[src, d.clone()]);
                }
                d
            }
            None => src,
        }
    }

    fn func(&mut self, f: MathFunc, args: &[Expr]) -> Operand {
        let m = |s: u8| Int(s as i32);
        match f {
            MathFunc::Min | MathFunc::Max => {
                let a = self.num(&args[0]);
                let b = self.num(&args[1]);
                let d = self.tmp_f();
                let fl = self.tmp8();
                let cmp = if f == MathFunc::Min { op::CP_LTF } else { op::CP_GTF };
                self.e(cmp, &[a.clone(), b.clone(), fl.clone()]);
                self.e(op::MOVEF_F, &[b, d.clone()]);
                let l = self.label();
                self.e(op::JR_FALSE, &[fl, Operand::Label(l)]);
                self.e(op::MOVEF_F, &[a, d.clone()]);
                self.place(l);
                d
            }
            MathFunc::Random => {
                let lo = self.i16_of(&args[0]);
                let hi = self.i16_of(&args[1]);
                let r = self.tmp16();
                self.e(op::RANDOM, &[lo, hi, r.clone()]);
                let d = self.tmp_f();
                self.e(op::MOVE16_F, &[r, d.clone()]);
                d
            }
            _ => {
                let a = self.num(&args[0]);
                let d = self.tmp_f();
                let s = match f {
                    MathFunc::Abs => sub::math::ABS,
                    MathFunc::Sqrt => sub::math::SQRT,
                    MathFunc::Floor => sub::math::FLOOR,
                    MathFunc::Ceil => sub::math::CEIL,
                    MathFunc::Round => sub::math::ROUND,
                    MathFunc::Sin => sub::math::SIN,
                    MathFunc::Cos => sub::math::COS,
                    MathFunc::Tan => sub::math::TAN,
                    MathFunc::Asin => sub::math::ASIN,
                    MathFunc::Acos => sub::math::ACOS,
                    MathFunc::Atan => sub::math::ATAN,
                    MathFunc::Ln => sub::math::LN,
                    MathFunc::Log => sub::math::LOG,
                    _ => unreachable!(),
                };
                self.e(op::MATH, &[m(s), a, d.clone()]);
                d
            }
        }
    }

    /// INPUT_DEVICE(READY_SI, layer 0, port, type 0 = keep, mode, 1 value, dest)
    fn ready_si(&mut self, port: u8, mode: i32, dest: Operand) {
        self.e(
            op::INPUT_DEVICE,
            &[Int(sub::input::READY_SI as i32), Int(0), Int(port as i32 - 1), Int(0), Int(mode), Int(1), dest],
        );
    }

    fn sensor_num(&mut self, s: &SensorRead) -> Operand {
        let d = self.tmp_f();
        match *s {
            SensorRead::Color(p, m) => {
                let mode = match m {
                    ColorMode::Reflected => 0,
                    ColorMode::Ambient => 1,
                    ColorMode::Color => 2,
                };
                self.ready_si(p, mode, d.clone());
            }
            SensorRead::Ultrasonic(p, m) => self.ready_si(p, if m == UltrasonicMode::Cm { 0 } else { 1 }, d.clone()),
            SensorRead::Gyro(p, m) => self.ready_si(p, if m == GyroMode::Angle { 0 } else { 1 }, d.clone()),
            SensorRead::InfraredProximity(p) => self.ready_si(p, 0, d.clone()),
            SensorRead::Timer(t) => {
                let start = Operand::Global(self.cx.timers[&t]);
                let now = self.tmp32();
                self.e(op::TIMER_READ_US, std::slice::from_ref(&now));
                self.e(op::SUB32, &[now.clone(), start, now.clone()]);
                self.e(op::MOVE32_F, &[now, d.clone()]);
                self.e(op::DIVF, &[d.clone(), Float(1_000_000.0), d.clone()]);
            }
            SensorRead::Motor(p, r) => match r {
                MotorReading::Degrees | MotorReading::Rotations => {
                    let t = self.tmp32();
                    self.e(op::OUTPUT_GET_COUNT, &[Int(0), Int(p.index() as i32), t.clone()]);
                    self.e(op::MOVE32_F, &[t, d.clone()]);
                    if r == MotorReading::Rotations {
                        self.e(op::DIVF, &[d.clone(), Float(360.0), d.clone()]);
                    }
                }
                MotorReading::Speed => {
                    let sp = self.tmp8();
                    let t = self.tmp32();
                    self.e(op::OUTPUT_READ, &[Int(0), Int(p.index() as i32), sp.clone(), t]);
                    self.e(op::MOVE8_F, &[sp, d.clone()]);
                }
            },
            SensorRead::ButtonId => {
                // EV3-G Brick Buttons ids: 1 left, 2 center, 3 right, 4 up, 5 down
                self.e(op::MOVEF_F, &[Float(0.0), d.clone()]);
                let f = self.tmp8();
                for (btn, id) in [("LEFT_BUTTON", 1.0), ("ENTER_BUTTON", 2.0), ("RIGHT_BUTTON", 3.0), ("UP_BUTTON", 4.0), ("DOWN_BUTTON", 5.0)] {
                    self.e(op::UI_BUTTON, &[Int(sub::ui_button::PRESSED as i32), Int(ev(btn)), f.clone()]);
                    let l = self.label();
                    self.e(op::JR_FALSE, &[f.clone(), Operand::Label(l)]);
                    self.e(op::MOVEF_F, &[Float(id), d.clone()]);
                    self.place(l);
                }
            }
            SensorRead::Touch(_) | SensorRead::Button(_) => unreachable!("boolean sensor"),
        }
        d
    }

    // ---------------------------------------------------------------- integer views
    fn i8_of(&mut self, e: &Expr) -> Operand {
        if let Some(c) = const_num(e) {
            return Int(c.trunc().clamp(-127.0, 127.0) as i32);
        }
        let f = self.num(e);
        let d = self.tmp8();
        self.e(op::MOVEF_8, &[f, d.clone()]);
        d
    }
    fn i16_of(&mut self, e: &Expr) -> Operand {
        if let Some(c) = const_num(e) {
            return Int(c.trunc().clamp(-32767.0, 32767.0) as i32);
        }
        let f = self.num(e);
        let d = self.tmp16();
        self.e(op::MOVEF_16, &[f, d.clone()]);
        d
    }
    fn i32_of(&mut self, e: &Expr) -> Operand {
        if let Some(c) = const_num(e) {
            return Int(c.trunc().clamp(-2147483647.0, 2147483647.0) as i32);
        }
        let f = self.num(e);
        let d = self.tmp32();
        self.e(op::MOVEF_32, &[f, d.clone()]);
        d
    }
    /// `value * factor` as an integer (ms from seconds, degrees from rotations ...).
    fn scaled_i32(&mut self, e: &Expr, factor: f64) -> Operand {
        if let Some(c) = const_num(e) {
            return Int((c * factor).round().clamp(-2147483647.0, 2147483647.0) as i32);
        }
        let f = self.num(e);
        let t = self.tmp_f();
        self.e(op::MULF, &[f, Float(factor as f32), t.clone()]);
        let d = self.tmp32();
        self.e(op::MOVEF_32, &[t, d.clone()]);
        d
    }

    // ---------------------------------------------------------------- booleans
    fn flag(&mut self, e: &Expr) -> Operand {
        match &e.kind {
            ExprKind::Bool(b) => Int(*b as i32),
            ExprKind::Var(v) => self.var(v).1,
            ExprKind::Unary { op: UnOp::Not, arg } => {
                let a = self.flag(arg);
                let d = self.tmp8();
                self.e(op::XOR8, &[a, Int(1), d.clone()]);
                d
            }
            ExprKind::Binary { op: bop, lhs, rhs } => {
                let lt = infer(lhs, &self.scope()).unwrap_or(Type::Number);
                match bop {
                    BinOp::And | BinOp::Or => {
                        let a = self.flag(lhs);
                        let b = self.flag(rhs);
                        let d = self.tmp8();
                        self.e(if *bop == BinOp::And { op::AND8 } else { op::OR8 }, &[a, b, d.clone()]);
                        d
                    }
                    BinOp::Eq | BinOp::Ne if lt == Type::Bool => {
                        let a = self.flag(lhs);
                        let b = self.flag(rhs);
                        let d = self.tmp8();
                        self.e(if *bop == BinOp::Eq { op::CP_EQ8 } else { op::CP_NEQ8 }, &[a, b, d.clone()]);
                        d
                    }
                    BinOp::Eq | BinOp::Ne if lt == Type::Text => {
                        let a = self.text(lhs);
                        let b = self.text(rhs);
                        let d = self.tmp8();
                        self.e(op::STRINGS, &[Int(sub::string::COMPARE as i32), a, b, d.clone()]);
                        if *bop == BinOp::Ne {
                            self.e(op::XOR8, &[d.clone(), Int(1), d.clone()]);
                        }
                        d
                    }
                    _ => {
                        let a = self.num(lhs);
                        let b = self.num(rhs);
                        let d = self.tmp8();
                        let o = match bop {
                            BinOp::Lt => op::CP_LTF,
                            BinOp::Le => op::CP_LTEQF,
                            BinOp::Gt => op::CP_GTF,
                            BinOp::Ge => op::CP_GTEQF,
                            BinOp::Eq => op::CP_EQF,
                            BinOp::Ne => op::CP_NEQF,
                            _ => unreachable!(),
                        };
                        self.e(o, &[a, b, d.clone()]);
                        d
                    }
                }
            }
            ExprKind::Sensor(SensorRead::Touch(p)) => {
                let v = self.tmp_f();
                self.ready_si(*p, 0, v.clone());
                let d = self.tmp8();
                self.e(op::CP_GTF, &[v, Float(0.5), d.clone()]);
                d
            }
            ExprKind::Sensor(SensorRead::Button(b)) => {
                let n = match b {
                    Button::Up => "UP_BUTTON",
                    Button::Down => "DOWN_BUTTON",
                    Button::Left => "LEFT_BUTTON",
                    Button::Right => "RIGHT_BUTTON",
                    Button::Center => "ENTER_BUTTON",
                    Button::Back => "BACK_BUTTON",
                    Button::Any => "ANY_BUTTON",
                };
                let d = self.tmp8();
                self.e(op::UI_BUTTON, &[Int(sub::ui_button::PRESSED as i32), Int(ev(n)), d.clone()]);
                d
            }
            _ => unreachable!("not a boolean expression (checked)"),
        }
    }

    // ---------------------------------------------------------------- text
    fn text(&mut self, e: &Expr) -> Operand {
        match infer(e, &self.scope()) {
            Some(Type::Number) => {
                let n = self.num(e);
                let d = self.tmp_s();
                // left aligned, max 20 chars, 4 decimals with trailing zeros stripped (firmware)
                self.e(op::STRINGS, &[Int(sub::string::VALUE_TO_STRING as i32), n, Int(-20), Int(4), d.clone()]);
                return d;
            }
            Some(Type::Bool) => {
                let f = self.flag(e);
                let d = self.tmp_s();
                self.e(op::STRINGS, &[Int(sub::string::DUPLICATE as i32), Str("False".into()), d.clone()]);
                let l = self.label();
                self.e(op::JR_FALSE, &[f, Operand::Label(l)]);
                self.e(op::STRINGS, &[Int(sub::string::DUPLICATE as i32), Str("True".into()), d.clone()]);
                self.place(l);
                return d;
            }
            _ => {}
        }
        match &e.kind {
            ExprKind::Text(s) => Str(s.clone()),
            ExprKind::Var(v) => self.var(v).1,
            ExprKind::Binary { op: BinOp::Add, lhs, rhs } => {
                // The firmware's STRINGS ADD is an unbounded sprintf: cut the right part so the
                // result fits TEXT_SIZE (all text values are <= TEXT_SIZE-1 bytes by construction).
                let a = self.text(lhs);
                let b = self.text(rhs);
                let la = self.tmp16();
                let m16 = self.tmp16();
                let m8 = self.tmp8();
                let tb = self.tmp_s();
                self.e(op::STRINGS, &[Int(sub::string::GET_SIZE as i32), a.clone(), la.clone()]);
                self.e(op::SUB16, &[Int(TEXT_SIZE as i32 - 1), la, m16.clone()]);
                self.e(op::MOVE16_8, &[m16, m8.clone()]);
                self.e(op::STRINGS, &[Int(sub::string::DUPLICATE as i32), b, tb.clone()]);
                self.e(op::WRITE8, &[Int(0), m8, tb.clone()]);
                let d = self.tmp_s();
                self.e(op::STRINGS, &[Int(sub::string::ADD as i32), a, tb, d.clone()]);
                d
            }
            _ => unreachable!("not a text expression (checked)"),
        }
    }

    // ---------------------------------------------------------------- statements
    fn body(&mut self, b: &[Stmt]) {
        for s in b {
            let m = self.mark();
            self.stmt(s);
            self.release(m);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Comment(_) => {}
            StmtKind::Unsupported { .. } => {}
            StmtKind::Set { var, value } => {
                let (t, o) = self.var(var);
                match t {
                    Type::Number => {
                        self.num_to(value, Some(o));
                    }
                    Type::Bool => {
                        let f = self.flag(value);
                        if f != o {
                            self.e(op::MOVE8_8, &[f, o]);
                        }
                    }
                    Type::Text => {
                        let t = self.text(value);
                        if t != o {
                            self.e(op::STRINGS, &[Int(sub::string::DUPLICATE as i32), t, o]);
                        }
                    }
                    Type::NumberArray => unreachable!(),
                }
            }
            StmtKind::SetIndex { var, index, value } => {
                let (_, h) = self.var(var);
                let i = self.i32_of(index);
                let v = self.num(value);
                self.e(op::ARRAY_WRITE, &[h, i, v]);
            }
            StmtKind::Append { var, value } => {
                let (_, h) = self.var(var);
                let v = self.num(value);
                let n = self.tmp32();
                let n1 = self.tmp32();
                self.e(op::ARRAY, &[Int(sub::array::SIZE as i32), h.clone(), n.clone()]);
                self.e(op::ADD32, &[n.clone(), Int(1), n1.clone()]);
                self.e(op::ARRAY, &[Int(sub::array::RESIZE as i32), h.clone(), n1]);
                self.e(op::ARRAY_WRITE, &[h, n, v]);
            }
            StmtKind::If { cond, then_body, else_body } => {
                let f = self.flag(cond);
                let l_else = self.label();
                let l_end = self.label();
                self.e(op::JR_FALSE, &[f, Operand::Label(l_else)]);
                let d0 = self.dirty;
                self.body(then_body);
                let d1 = self.dirty;
                if else_body.is_empty() {
                    self.place(l_else);
                    self.dirty = d0 || d1;
                } else {
                    self.e(op::JR, &[Operand::Label(l_end)]);
                    self.place(l_else);
                    self.dirty = d0;
                    self.body(else_body);
                    self.dirty = self.dirty || d1;
                    self.place(l_end);
                }
            }
            StmtKind::Repeat { count, body } => {
                self.sync();
                let cnt = if let Some(c) = const_num(count) {
                    Float(c as f32)
                } else {
                    let t = self.tmp_f();
                    self.num_to(count, Some(t.clone()))
                };
                let i = self.tmp_f();
                let f = self.tmp8();
                self.e(op::MOVEF_F, &[Float(0.0), i.clone()]);
                let top = self.label();
                let end = self.label();
                self.place(top);
                self.e(op::CP_LTF, &[i.clone(), cnt, f.clone()]);
                self.e(op::JR_FALSE, &[f, Operand::Label(end)]);
                self.loop_body(body, end);
                self.e(op::ADDF, &[i.clone(), Float(1.0), i]);
                self.e(op::JR, &[Operand::Label(top)]);
                self.place(end);
                self.after_loop();
            }
            StmtKind::Forever { body } => {
                self.sync();
                let top = self.label();
                let end = self.label();
                self.place(top);
                self.loop_body(body, end);
                self.e(op::JR, &[Operand::Label(top)]);
                self.place(end);
                self.after_loop();
            }
            StmtKind::While { cond, body } | StmtKind::RepeatUntil { cond, body } => {
                self.sync();
                let top = self.label();
                let end = self.label();
                self.place(top);
                let m = self.mark();
                let f = self.flag(cond);
                let jump = if matches!(s.kind, StmtKind::While { .. }) { op::JR_FALSE } else { op::JR_TRUE };
                self.e(jump, &[f, Operand::Label(end)]);
                self.release(m);
                self.loop_body(body, end);
                self.e(op::JR, &[Operand::Label(top)]);
                self.place(end);
                self.after_loop();
            }
            StmtKind::Break => {
                let d = self.dirty;
                let lp = self.loops.last_mut().expect("break outside loop (checked)");
                lp.break_dirty |= d;
                let end = lp.end;
                self.e(op::JR, &[Operand::Label(end)]);
            }
            StmtKind::Wait(Wait::Seconds(e)) => {
                self.sync();
                let ms = self.scaled_i32(e, 1000.0);
                let t = self.tmp32();
                self.e(op::TIMER_WAIT, &[ms, t.clone()]);
                self.e(op::TIMER_READY, &[t]);
            }
            StmtKind::Wait(Wait::Until(c)) => {
                self.sync();
                let top = self.label();
                let end = self.label();
                let t = self.tmp32();
                self.place(top);
                let m = self.mark();
                let f = self.flag(c);
                self.e(op::JR_TRUE, &[f, Operand::Label(end)]);
                self.release(m);
                // poll every millisecond
                self.e(op::TIMER_WAIT, &[Int(1), t.clone()]);
                self.e(op::TIMER_READY, &[t]);
                self.e(op::JR, &[Operand::Label(top)]);
                self.place(end);
            }
            StmtKind::Motor(m) => self.motor(m),
            StmtKind::Move(m) => self.move_cmd(m),
            StmtKind::Screen(c) => self.screen(c),
            StmtKind::Sound(SoundCmd::Tone { freq, seconds, volume, wait }) => {
                let v = self.i8_of(volume);
                let f = self.i16_of(freq);
                let ms = self.scaled_i16(seconds, 1000.0);
                self.e(op::SOUND, &[Int(sub::sound::TONE as i32), v, f, ms]);
                if *wait {
                    self.sync();
                    self.e(op::SOUND_READY, &[]);
                }
            }
            StmtKind::Sound(SoundCmd::Stop) => self.e(op::SOUND, &[Int(sub::sound::BREAK as i32)]),
            StmtKind::Light { color, pulse } => {
                let name = match (color, pulse) {
                    (None, _) => "LED_BLACK",
                    (Some(LightColor::Green), false) => "LED_GREEN",
                    (Some(LightColor::Orange), false) => "LED_ORANGE",
                    (Some(LightColor::Red), false) => "LED_RED",
                    (Some(LightColor::Green), true) => "LED_GREEN_PULSE",
                    (Some(LightColor::Orange), true) => "LED_ORANGE_PULSE",
                    (Some(LightColor::Red), true) => "LED_RED_PULSE",
                };
                self.e(op::UI_WRITE, &[Int(sub::ui_write::LED as i32), Int(ev(name))]);
            }
            StmtKind::TimerReset { timer } => {
                let g = Operand::Global(self.cx.timers[timer]);
                self.e(op::TIMER_READ_US, &[g]);
            }
            StmtKind::GyroReset { port } => {
                // a mode change resets the gyro angle (rate mode, then back to angle mode)
                let t = self.tmp_f();
                self.ready_si(*port, 1, t.clone());
                self.ready_si(*port, 0, t);
            }
            StmtKind::Call { name, args } => {
                let (obj, types) = self.cx.funcs[name].clone();
                let mut ops = vec![Int(obj as i32), Int(args.len() as i32)];
                for (a, t) in args.iter().zip(types) {
                    let o = match t {
                        Type::Number => self.num(a),
                        Type::Bool => self.flag(a),
                        Type::Text => self.text(a),
                        Type::NumberArray => unreachable!(),
                    };
                    ops.push(o);
                }
                self.e(op::CALL, &ops);
                if self.cx.draws.get(name).copied().unwrap_or(false) {
                    self.dirty = true;
                }
            }
            StmtKind::Stop => {
                self.sync();
                self.e(op::PROGRAM_STOP, &[Int(ev("CURRENT_SLOT"))]);
            }
        }
    }

    fn scaled_i16(&mut self, e: &Expr, factor: f64) -> Operand {
        if let Some(c) = const_num(e) {
            return Int((c * factor).round().clamp(0.0, 32767.0) as i32);
        }
        let f = self.num(e);
        let t = self.tmp_f();
        self.e(op::MULF, &[f, Float(factor as f32), t.clone()]);
        let d = self.tmp16();
        self.e(op::MOVEF_16, &[t, d.clone()]);
        d
    }

    fn loop_body(&mut self, body: &[Stmt], end: Label) {
        self.loops.push(LoopCx { end, break_dirty: false });
        self.dirty = false;
        self.body(body);
        // end of an iteration is a user-visible step
        self.sync();
    }

    fn after_loop(&mut self) {
        let lp = self.loops.pop().unwrap();
        self.dirty = lp.break_dirty;
    }

    // ---------------------------------------------------------------- motors
    fn motor(&mut self, m: &MotorCmd) {
        let bits = Int(m.port.bit() as i32);
        match &m.action {
            MotorAction::On { power } => {
                let p = self.i8_of(power);
                self.e(op::OUTPUT_SPEED, &[Int(0), bits.clone(), p]);
                self.e(op::OUTPUT_START, &[Int(0), bits]);
            }
            MotorAction::Raw { power } => {
                let p = self.i8_of(power);
                self.e(op::OUTPUT_POWER, &[Int(0), bits.clone(), p]);
                self.e(op::OUTPUT_START, &[Int(0), bits]);
            }
            MotorAction::Off { brake } => self.e(op::OUTPUT_STOP, &[Int(0), bits, Int(*brake as i32)]),
            MotorAction::ResetRotation => self.e(op::OUTPUT_CLR_COUNT, &[Int(0), bits]),
            MotorAction::OnFor { power, amount, unit, brake } => {
                let (speed, amt) = self.signed_amount(power, amount, *unit);
                let brake = Int(*brake as i32);
                if *unit == Unit::Seconds {
                    self.e(op::OUTPUT_TIME_SPEED, &[Int(0), bits.clone(), speed, Int(0), amt, Int(0), brake]);
                } else {
                    self.e(op::OUTPUT_STEP_SPEED, &[Int(0), bits.clone(), speed, Int(0), amt, Int(0), brake]);
                }
                self.sync();
                self.e(op::OUTPUT_READY, &[Int(0), bits]);
            }
        }
    }

    /// Speed (DATA8) and positive amount (DATA32: degrees or ms). A negative distance turns the
    /// motor backwards (EV3-G behaviour); time is clamped at 0.
    fn signed_amount(&mut self, power: &Expr, amount: &Expr, unit: Unit) -> (Operand, Operand) {
        let factor = match unit {
            Unit::Degrees => 1.0,
            Unit::Rotations => 360.0,
            Unit::Seconds => 1000.0,
        };
        if let (Some(p), Some(a)) = (const_num(power), const_num(amount)) {
            let (p, a) = if unit != Unit::Seconds && a < 0.0 { (-p, -a) } else { (p, a.max(0.0)) };
            return (Int(p.trunc().clamp(-100.0, 100.0) as i32), Int((a * factor).round() as i32));
        }
        let pf = self.tmp_f();
        let af = self.tmp_f();
        self.num_to(power, Some(pf.clone()));
        self.num_to(amount, Some(af.clone()));
        if factor != 1.0 {
            self.e(op::MULF, &[af.clone(), Float(factor as f32), af.clone()]);
        }
        let f = self.tmp8();
        let l = self.label();
        self.e(op::CP_LTF, &[af.clone(), Float(0.0), f.clone()]);
        self.e(op::JR_FALSE, &[f, Operand::Label(l)]);
        if unit == Unit::Seconds {
            self.e(op::MOVEF_F, &[Float(0.0), af.clone()]);
        } else {
            self.e(op::MATH, &[Int(sub::math::NEGATE as i32), af.clone(), af.clone()]);
            self.e(op::MATH, &[Int(sub::math::NEGATE as i32), pf.clone(), pf.clone()]);
        }
        self.place(l);
        let s8 = self.tmp8();
        let a32 = self.tmp32();
        self.e(op::MOVEF_8, &[pf, s8.clone()]);
        self.e(op::MOVEF_32, &[af, a32.clone()]);
        (s8, a32)
    }

    /// Speed + turn ratio for OUTPUT_*_SYNC (c_output.c: positive turn slows the second
    /// (higher port) motor, |turn| > 100 reverses it).
    fn sync_params(&mut self, m: &MoveCmd, a: &Expr, b: &Expr) -> (Operand, Operand) {
        let left_first = m.left.index() < m.right.index();
        match m.style {
            MoveStyle::Steer => {
                // a = steering -100..100, b = power; turn = 2 * steering towards the right motor
                let sign = if left_first { 2.0 } else { -2.0 };
                let speed = self.i8_of(b);
                let turn = if let Some(s) = const_num(a) {
                    Int((s.clamp(-100.0, 100.0) * sign) as i32)
                } else {
                    let s = self.num(a);
                    let t = self.tmp_f();
                    self.e(op::MULF, &[s, Float(sign as f32), t.clone()]);
                    let d = self.tmp16();
                    self.e(op::MOVEF_16, &[t, d.clone()]);
                    d
                };
                (speed, turn)
            }
            MoveStyle::Tank => {
                let (fe, se) = if left_first { (a, b) } else { (b, a) };
                if let (Some(x), Some(y)) = (const_num(fe), const_num(se)) {
                    let (sp, tu) = tank_turn(x, y);
                    return (Int(sp.trunc().clamp(-100.0, 100.0) as i32), Int(tu.round() as i32));
                }
                let x = self.tmp_f();
                let y = self.tmp_f();
                self.num_to(fe, Some(x.clone()));
                self.num_to(se, Some(y.clone()));
                let ax = self.tmp_f();
                let ay = self.tmp_f();
                let sp = self.tmp_f();
                let tu = self.tmp_f();
                let f = self.tmp8();
                let abs = Int(sub::math::ABS as i32);
                self.e(op::MATH, &[abs.clone(), x.clone(), ax.clone()]);
                self.e(op::MATH, &[abs, y.clone(), ay.clone()]);
                let l_else = self.label();
                let l_zero = self.label();
                let l_done = self.label();
                self.e(op::CP_LTF, &[ax, ay, f.clone()]);
                self.e(op::JR_TRUE, &[f.clone(), Operand::Label(l_else)]);
                // |x| >= |y|: speed x, turn = 100 - 100*y/x
                self.e(op::MOVEF_F, &[x.clone(), sp.clone()]);
                self.e(op::CP_EQF, &[x.clone(), Float(0.0), f.clone()]);
                self.e(op::JR_TRUE, &[f, Operand::Label(l_zero)]);
                self.e(op::DIVF, &[y.clone(), x.clone(), tu.clone()]);
                self.e(op::MULF, &[tu.clone(), Float(100.0), tu.clone()]);
                self.e(op::SUBF, &[Float(100.0), tu.clone(), tu.clone()]);
                self.e(op::JR, &[Operand::Label(l_done)]);
                self.place(l_zero);
                self.e(op::MOVEF_F, &[Float(0.0), tu.clone()]);
                self.e(op::JR, &[Operand::Label(l_done)]);
                // |y| > |x|: speed y, turn = 100*x/y - 100
                self.place(l_else);
                self.e(op::MOVEF_F, &[y.clone(), sp.clone()]);
                self.e(op::DIVF, &[x, y, tu.clone()]);
                self.e(op::MULF, &[tu.clone(), Float(100.0), tu.clone()]);
                self.e(op::SUBF, &[tu.clone(), Float(100.0), tu.clone()]);
                self.place(l_done);
                let s8 = self.tmp8();
                let t16 = self.tmp16();
                self.e(op::MOVEF_8, &[sp, s8.clone()]);
                self.e(op::MOVEF_16, &[tu, t16.clone()]);
                (s8, t16)
            }
        }
    }

    fn move_cmd(&mut self, m: &MoveCmd) {
        let bits = Int((m.left.bit() | m.right.bit()) as i32);
        match &m.action {
            MoveAction::Off { brake } => self.e(op::OUTPUT_STOP, &[Int(0), bits, Int(*brake as i32)]),
            MoveAction::On { a, b } => {
                let (sp, tu) = self.sync_params(m, a, b);
                // STEP 0 = run until stopped (c_output.c)
                self.e(op::OUTPUT_STEP_SYNC, &[Int(0), bits, sp, tu, Int(0), Int(0)]);
            }
            MoveAction::OnFor { a, b, amount, unit, brake } => {
                let (sp, tu) = self.sync_params(m, a, b);
                // negative distance: reverse
                let (sp, amt) = self.signed_sync_amount(sp, amount, *unit);
                let o = if *unit == Unit::Seconds { op::OUTPUT_TIME_SYNC } else { op::OUTPUT_STEP_SYNC };
                self.e(o, &[Int(0), bits.clone(), sp, tu, amt, Int(*brake as i32)]);
                self.sync();
                self.e(op::OUTPUT_READY, &[Int(0), bits]);
            }
        }
    }

    fn signed_sync_amount(&mut self, speed: Operand, amount: &Expr, unit: Unit) -> (Operand, Operand) {
        let factor = match unit {
            Unit::Degrees => 1.0,
            Unit::Rotations => 360.0,
            Unit::Seconds => 1000.0,
        };
        if let Some(a) = const_num(amount) {
            let v = (a * factor).round();
            if unit == Unit::Seconds || v >= 0.0 {
                return (speed, Int(v.max(0.0) as i32));
            }
            let neg = match speed {
                Int(s) => Int(-s),
                other => {
                    let d = self.tmp8();
                    self.e(op::MOVE8_8, &[other, d.clone()]);
                    self.e(op::MUL8, &[d.clone(), Int(-1), d.clone()]);
                    d
                }
            };
            return (neg, Int(-v as i32));
        }
        let (dummy_p, amt) = {
            let one = Expr::num(1.0);
            self.signed_amount(&one, amount, unit)
        };
        // dummy_p is +1 or -1 (sign of the amount): multiply the speed with it
        let s8 = self.tmp8();
        self.e(op::MOVE8_8, &[speed, s8.clone()]);
        self.e(op::MUL8, &[s8.clone(), dummy_p, s8.clone()]);
        (s8, amt)
    }

    // ---------------------------------------------------------------- display
    fn color(invert: bool) -> Operand {
        Int(if invert { ev("BG_COLOR") } else { ev("FG_COLOR") })
    }

    fn screen(&mut self, c: &ScreenCmd) {
        let d = |s: u8| Int(s as i32);
        match c {
            ScreenCmd::Update => {
                self.update();
                return;
            }
            ScreenCmd::Clear => self.e(op::UI_DRAW, &[d(sub::ui_draw::CLEAN)]),
            ScreenCmd::Text { value, x, y, font, invert } => {
                let parts = text_parts(value, &self.scope());
                if self.cx.plan.at_run_time(&parts) {
                    // a text variable that may hold Chinese: the text routine reads it on the brick
                    let t = self.text(value);
                    let x = self.i16_of(x);
                    let y = self.i16_of(y);
                    let obj = self.cx.extra(Extra::TextRoutine(glyph_scale(*font)));
                    let (fg, bg) = (Self::color(*invert), Self::color(!*invert));
                    self.e(op::CALL, &[Int(obj as i32), Int(7), fg, bg, Int(*font as i32), Int(ASCII_DY[*font as usize]), x, y, t]);
                } else if has_glyph_chars(&parts) {
                    self.text_pieces(&parts, x, y, *font, *invert);
                } else {
                    let t = self.text(value);
                    let x = self.i16_of(x);
                    let y = self.i16_of(y);
                    self.e(op::UI_DRAW, &[d(sub::ui_draw::SELECT_FONT), Int(*font as i32)]);
                    self.e(op::UI_DRAW, &[d(sub::ui_draw::TEXT), Self::color(*invert), x, y, t]);
                }
            }
            ScreenCmd::Line { x1, y1, x2, y2, invert } => {
                let a = self.i16_of(x1);
                let b = self.i16_of(y1);
                let c2 = self.i16_of(x2);
                let e2 = self.i16_of(y2);
                self.e(op::UI_DRAW, &[d(sub::ui_draw::LINE), Self::color(*invert), a, b, c2, e2]);
            }
            ScreenCmd::Rect { x, y, w, h, style } => {
                let a = self.i16_of(x);
                let b = self.i16_of(y);
                let c2 = self.i16_of(w);
                let e2 = self.i16_of(h);
                let s = if style.fill { sub::ui_draw::FILLRECT } else { sub::ui_draw::RECT };
                self.e(op::UI_DRAW, &[d(s), Self::color(style.invert), a, b, c2, e2]);
            }
            ScreenCmd::Circle { x, y, r, style } => {
                let a = self.i16_of(x);
                let b = self.i16_of(y);
                let c2 = self.i16_of(r);
                let s = if style.fill { sub::ui_draw::FILLCIRCLE } else { sub::ui_draw::CIRCLE };
                self.e(op::UI_DRAW, &[d(s), Self::color(style.invert), a, b, c2]);
            }
            // (replaced by rectangles before the code is made: ev3_ir::lower_images)
            ScreenCmd::Image { .. } => {}
            ScreenCmd::Pixel { x, y, invert } => {
                let a = self.i16_of(x);
                let b = self.i16_of(y);
                self.e(op::UI_DRAW, &[d(sub::ui_draw::PIXEL), Self::color(*invert), a, b]);
            }
        }
        self.dirty = true;
    }

    /// `base + off` as a DATA16 operand.
    fn add16(&mut self, base: &Operand, off: i32) -> Operand {
        if off == 0 {
            return base.clone();
        }
        if let Int(v) = base {
            return Int(v + off);
        }
        let d = self.tmp16();
        self.e(op::ADD16, &[base.clone(), Int(off), d.clone()]);
        d
    }

    /// A text with characters the brick fonts do not have, laid out here: ASCII runs are drawn
    /// with the brick font, every other character by its glyph object, changing pieces (numbers)
    /// where the pieces before them end. Every piece gets a background of the line's height, as
    /// the firmware's text cells have one.
    fn text_pieces(&mut self, parts: &[TextPart], x: &Expr, y: &Expr, font: u8, invert: bool) {
        let d = |s: u8| Int(s as i32);
        let scale = glyph_scale(font);
        let cw = cell_width(scale);
        let line_h = LINE_HEIGHT * scale as i32;
        let (fg, bg) = (Self::color(invert), Self::color(!invert));
        let x0 = self.i16_of(x);
        let y0 = self.i16_of(y);
        let ya = self.add16(&y0, ASCII_DY[font as usize]);
        // the next piece is drawn at base + off
        let mut base = x0;
        let mut off = 0;
        for (k, part) in parts.iter().enumerate() {
            match part {
                TextPart::Fixed(s, _) => {
                    let mut rest = *s;
                    while !rest.is_empty() {
                        let n = rest.find(|c: char| !c.is_ascii()).unwrap_or(rest.len());
                        if n > 0 {
                            let xa = self.add16(&base, off);
                            let w = n as i32 * cw;
                            self.e(op::UI_DRAW, &[d(sub::ui_draw::FILLRECT), bg.clone(), xa.clone(), y0.clone(), Int(w), Int(line_h)]);
                            self.e(op::UI_DRAW, &[d(sub::ui_draw::SELECT_FONT), Int(font as i32)]);
                            self.e(op::UI_DRAW, &[d(sub::ui_draw::TEXT), fg.clone(), xa, ya.clone(), Str(rest[..n].to_string())]);
                            off += w;
                            rest = &rest[n..];
                        }
                        if let Some(c) = rest.chars().next() {
                            let xa = self.add16(&base, off);
                            let obj = self.cx.glyph(c, scale);
                            self.e(op::CALL, &[Int(obj as i32), Int(4), fg.clone(), bg.clone(), xa, y0.clone()]);
                            off += ev3_glyphs::glyph_or_box(c).advance as i32 * scale as i32;
                            rest = &rest[c.len_utf8()..];
                        }
                    }
                }
                TextPart::Changing(e, _) => {
                    let t = self.text(e);
                    let xa = self.add16(&base, off);
                    let w = self.tmp16();
                    self.e(op::STRINGS, &[Int(sub::string::GET_SIZE as i32), t.clone(), w.clone()]);
                    self.e(op::MUL16, &[w.clone(), Int(cw), w.clone()]);
                    self.e(op::UI_DRAW, &[d(sub::ui_draw::FILLRECT), bg.clone(), xa.clone(), y0.clone(), w.clone(), Int(line_h)]);
                    self.e(op::UI_DRAW, &[d(sub::ui_draw::SELECT_FONT), Int(font as i32)]);
                    self.e(op::UI_DRAW, &[d(sub::ui_draw::TEXT), fg.clone(), xa.clone(), ya.clone(), t]);
                    if k + 1 < parts.len() {
                        let next = self.tmp16();
                        self.e(op::ADD16, &[xa, w, next.clone()]);
                        base = next;
                        off = 0;
                    }
                }
            }
        }
    }

    fn finish(mut self, name: &str, kind: ObjectKind, is_sub: bool) -> Result<Object, String> {
        self.sync();
        if is_sub {
            self.e(op::RETURN, &[]);
        }
        self.e(op::OBJECT_END, &[]);
        let code = self.code.finish().map_err(|e| e.to_string())?;
        Ok(Object { name: name.into(), kind, local_bytes: self.max_local, code })
    }
}

/// Tank (first, second) motor speeds → (speed, turn) for the sync commands.
pub fn tank_turn(first: f64, second: f64) -> (f64, f64) {
    if first.abs() >= second.abs() {
        if first == 0.0 {
            (0.0, 0.0)
        } else {
            (first, 100.0 - 100.0 * second / first)
        }
    } else {
        (second, 100.0 * first / second - 100.0)
    }
}

/// `GLYPH(fg, bg, x, y)`: background cell, then the glyph as filled rectangles.
fn glyph_object(cx: &Ctx, c: char, scale: u8) -> Result<Object, String> {
    let g = if c == '\0' { ev3_glyphs::missing_glyph() } else { ev3_glyphs::glyph_or_box(c) };
    let s = scale as i32;
    let d = |v: u8| Int(v as i32);
    let mut fx = Fx::new(cx);
    let fg = Operand::Local(fx.alloc(1));
    let bg = Operand::Local(fx.alloc(1));
    let x = Operand::Local(fx.alloc(2));
    let y = Operand::Local(fx.alloc(2));
    if g.advance > 0 {
        fx.e(op::UI_DRAW, &[d(sub::ui_draw::FILLRECT), bg, x.clone(), y.clone(), Int(g.advance as i32 * s), Int(LINE_HEIGHT * s)]);
    }
    // x + column and y + row are computed once each
    let mut xs: HashMap<i32, Operand> = HashMap::new();
    let mut ys: HashMap<i32, Operand> = HashMap::new();
    for r in g.rects() {
        let xa = match xs.get(&r.x) {
            Some(o) => o.clone(),
            None => {
                let o = fx.add16(&x, r.x * s);
                xs.insert(r.x, o.clone());
                o
            }
        };
        let ya = match ys.get(&r.y) {
            Some(o) => o.clone(),
            None => {
                let o = fx.add16(&y, r.y * s);
                ys.insert(r.y, o.clone());
                o
            }
        };
        if r.w * s == 1 && r.h * s == 1 {
            fx.e(op::UI_DRAW, &[d(sub::ui_draw::PIXEL), fg.clone(), xa, ya]);
        } else {
            fx.e(op::UI_DRAW, &[d(sub::ui_draw::FILLRECT), fg.clone(), xa, ya, Int(r.w * s), Int(r.h * s)]);
        }
    }
    fx.finish(&format!("GLYPH_{:04X}_{scale}", c as u32), ObjectKind::SubCall { params: vec![0x80, 0x80, 0x81, 0x81] }, true)
}

/// `TEXT(fg, bg, font, dy, x, y, text)`: draws a text that is only known on the brick. A text
/// that turns out to be all ASCII is drawn the plain way, exactly like in a program without
/// glyphs. Otherwise the UTF-8 bytes are read one character at a time: ASCII goes to the brick
/// font, everything else to the glyph of that character (all characters the program's texts
/// contain are known here).
fn text_routine(cx: &Ctx, scale: u8) -> Result<Object, String> {
    let s = scale as i32;
    let cw = cell_width(scale);
    let line_h = LINE_HEIGHT * s;
    let d = |v: u8| Int(v as i32);
    let mut fx = Fx::new(cx);
    let fg = Operand::Local(fx.alloc(1));
    let bg = Operand::Local(fx.alloc(1));
    let font = Operand::Local(fx.alloc(1));
    let dy = Operand::Local(fx.alloc(1));
    let x = Operand::Local(fx.alloc(2));
    let y = Operand::Local(fx.alloc(2));
    let text = Operand::Local(fx.alloc(TEXT_SIZE));
    let (i, j, b, t8, f) = (fx.tmp8(), fx.tmp8(), fx.tmp8(), fx.tmp8(), fx.tmp8());
    // one ASCII character as a text
    let one = Operand::Local(fx.alloc(2));
    let ya = fx.tmp16();
    let (cp, t32) = (fx.tmp32(), fx.tmp32());
    let (top, end, lead, below_e0, three, skip, draw, miss) =
        (fx.label(), fx.label(), fx.label(), fx.label(), fx.label(), fx.label(), fx.label(), fx.label());
    let jump = |fx: &mut Fx, l: Label| fx.e(op::JR, &[Operand::Label(l)]);
    let jump_if = |fx: &mut Fx, f: &Operand, l: Label| fx.e(op::JR_TRUE, &[f.clone(), Operand::Label(l)]);
    // next byte of the character at i + k; a text cut in the middle of a character ends here
    let next_byte = |fx: &mut Fx, k: i32| {
        fx.e(op::ADD8, &[i.clone(), Int(k), j.clone()]);
        fx.e(op::READ8, &[text.clone(), j.clone(), b.clone()]);
        fx.e(op::CP_EQ8, &[b.clone(), Int(0), f.clone()]);
        fx.e(op::JR_TRUE, &[f.clone(), Operand::Label(end)]);
        fx.e(op::AND8, &[b.clone(), Int(0x3F), t8.clone()]);
        fx.e(op::MOVE8_32, &[t8.clone(), t32.clone()]);
    };
    // ---- any character outside ASCII? (bytes are signed: 0x80.. is negative)
    let (scan, mixed) = (fx.label(), fx.label());
    fx.e(op::MOVE8_8, &[Int(0), i.clone()]);
    fx.place(scan);
    fx.e(op::READ8, &[text.clone(), i.clone(), b.clone()]);
    fx.e(op::CP_LT8, &[b.clone(), Int(0), f.clone()]);
    jump_if(&mut fx, &f, mixed);
    fx.e(op::ADD8, &[i.clone(), Int(1), i.clone()]);
    fx.e(op::CP_EQ8, &[b.clone(), Int(0), f.clone()]);
    fx.e(op::JR_FALSE, &[f.clone(), Operand::Label(scan)]);
    fx.e(op::UI_DRAW, &[d(sub::ui_draw::SELECT_FONT), font.clone()]);
    fx.e(op::UI_DRAW, &[d(sub::ui_draw::TEXT), fg.clone(), x.clone(), y.clone(), text.clone()]);
    jump(&mut fx, end);
    // ---- a line with glyphs
    fx.place(mixed);
    fx.e(op::MOVE8_16, &[dy, ya.clone()]);
    fx.e(op::ADD16, &[y.clone(), ya.clone(), ya.clone()]);
    fx.e(op::MOVE8_8, &[Int(0), i.clone()]);
    fx.e(op::WRITE8, &[Int(0), Int(1), one.clone()]);
    fx.place(top);
    fx.e(op::READ8, &[text.clone(), i.clone(), b.clone()]);
    fx.e(op::CP_EQ8, &[b.clone(), Int(0), f.clone()]);
    jump_if(&mut fx, &f, end);
    // bytes are signed: 0x80.. is negative
    fx.e(op::CP_LT8, &[b.clone(), Int(0), f.clone()]);
    jump_if(&mut fx, &f, lead);
    // ---- ASCII
    fx.e(op::WRITE8, &[b.clone(), Int(0), one.clone()]);
    fx.e(op::UI_DRAW, &[d(sub::ui_draw::FILLRECT), bg.clone(), x.clone(), y.clone(), Int(cw), Int(line_h)]);
    fx.e(op::UI_DRAW, &[d(sub::ui_draw::SELECT_FONT), font]);
    fx.e(op::UI_DRAW, &[d(sub::ui_draw::TEXT), fg.clone(), x.clone(), ya, one]);
    fx.e(op::ADD16, &[x.clone(), Int(cw), x.clone()]);
    fx.e(op::ADD8, &[i.clone(), Int(1), i.clone()]);
    jump(&mut fx, top);
    // ---- first byte of a longer character: 0xC0..0xDF two bytes, 0xE0..0xEF three, 0xF0.. four
    fx.place(lead);
    fx.e(op::CP_LT8, &[b.clone(), Int(0xE0 - 256), f.clone()]);
    jump_if(&mut fx, &f, below_e0);
    fx.e(op::CP_LT8, &[b.clone(), Int(0xF0 - 256), f.clone()]);
    jump_if(&mut fx, &f, three);
    // four bytes: not in the glyph table. One box; its other bytes are skipped below.
    fx.e(op::ADD8, &[i.clone(), Int(1), i.clone()]);
    jump(&mut fx, miss);
    fx.place(below_e0);
    fx.e(op::CP_LT8, &[b.clone(), Int(0xC0 - 256), f.clone()]);
    jump_if(&mut fx, &f, skip);
    // two bytes: 110xxxxx 10xxxxxx
    fx.e(op::AND8, &[b.clone(), Int(0x1F), t8.clone()]);
    fx.e(op::MOVE8_32, &[t8.clone(), cp.clone()]);
    fx.e(op::MUL32, &[cp.clone(), Int(64), cp.clone()]);
    next_byte(&mut fx, 1);
    fx.e(op::ADD32, &[cp.clone(), t32.clone(), cp.clone()]);
    fx.e(op::ADD8, &[i.clone(), Int(2), i.clone()]);
    jump(&mut fx, draw);
    // three bytes: 1110xxxx 10xxxxxx 10xxxxxx
    fx.place(three);
    fx.e(op::AND8, &[b.clone(), Int(0x0F), t8.clone()]);
    fx.e(op::MOVE8_32, &[t8.clone(), cp.clone()]);
    fx.e(op::MUL32, &[cp.clone(), Int(4096), cp.clone()]);
    next_byte(&mut fx, 1);
    fx.e(op::MUL32, &[t32.clone(), Int(64), t32.clone()]);
    fx.e(op::ADD32, &[cp.clone(), t32.clone(), cp.clone()]);
    next_byte(&mut fx, 2);
    fx.e(op::ADD32, &[cp.clone(), t32.clone(), cp.clone()]);
    fx.e(op::ADD8, &[i.clone(), Int(3), i.clone()]);
    jump(&mut fx, draw);
    // a byte from the middle of a character
    fx.place(skip);
    fx.e(op::ADD8, &[i.clone(), Int(1), i.clone()]);
    jump(&mut fx, top);
    // ---- cp = the character: find its glyph (binary search over the characters in use)
    fx.place(draw);
    let items: Vec<(i32, u32, i32)> = cx
        .plan
        .drawn_at_run_time
        .iter()
        .filter(|c| ev3_glyphs::has_glyph(**c))
        .map(|c| (*c as i32, cx.glyph(*c, scale), ev3_glyphs::glyph_or_box(*c).advance as i32 * s))
        .collect();
    let call = |fx: &mut Fx, obj: u32, adv: i32| {
        fx.e(op::CALL, &[Int(obj as i32), Int(4), fg.clone(), bg.clone(), x.clone(), y.clone()]);
        fx.e(op::ADD16, &[x.clone(), Int(adv), x.clone()]);
        fx.e(op::JR, &[Operand::Label(top)]);
    };
    fn search(fx: &mut Fx, items: &[(i32, u32, i32)], cp: &Operand, f: &Operand, miss: Label, call: &dyn Fn(&mut Fx, u32, i32)) {
        if items.len() <= 2 {
            for (code, obj, adv) in items {
                let next = fx.label();
                fx.e(op::CP_EQ32, &[cp.clone(), Int(*code), f.clone()]);
                fx.e(op::JR_FALSE, &[f.clone(), Operand::Label(next)]);
                call(fx, *obj, *adv);
                fx.place(next);
            }
            fx.e(op::JR, &[Operand::Label(miss)]);
        } else {
            let mid = items.len() / 2;
            let low = fx.label();
            fx.e(op::CP_LT32, &[cp.clone(), Int(items[mid].0), f.clone()]);
            fx.e(op::JR_TRUE, &[f.clone(), Operand::Label(low)]);
            search(fx, &items[mid..], cp, f, miss, call);
            fx.place(low);
            search(fx, &items[..mid], cp, f, miss, call);
        }
    }
    search(&mut fx, &items, &cp, &f, miss, &call);
    fx.place(miss);
    call(&mut fx, cx.glyph('\0', scale), ev3_glyphs::FULL_WIDTH * s);
    fx.place(end);
    fx.finish(
        &format!("TEXT_{scale}"),
        ObjectKind::SubCall { params: vec![0x80, 0x80, 0x80, 0x80, 0x81, 0x81, 0x84, TEXT_SIZE as u8] },
        true,
    )
}

fn draws_directly(body: &[Stmt]) -> bool {
    let mut d = false;
    walk_stmts(body, &mut |s| {
        if matches!(s.kind, StmtKind::Screen(_)) {
            d = true
        }
    });
    d
}

pub fn generate(p: &Program, opts: &CompileOptions) -> Result<Compiled, String> {
    // ---- globals
    let mut g = Globals { next: 0 };
    let mut vars = HashMap::new();
    let mut syms = vec![];
    for v in &p.vars {
        let (size, align) = match v.ty() {
            Type::Number => (4, 4),
            Type::Bool => (1, 1),
            Type::Text => (TEXT_SIZE, 1),
            Type::NumberArray => (2, 2),
        };
        let off = g.alloc(size, align);
        vars.insert(v.name.clone(), (v.ty(), off));
        syms.push(Symbol { name: v.name.clone(), ty: v.ty(), offset: off, size });
    }
    // timers used anywhere
    let mut used_timers: Vec<u8> = vec![];
    for b in p.functions.iter().map(|f| &f.body).chain(p.threads.iter().map(|t| &t.body)) {
        walk_stmts(b, &mut |s| {
            if let StmtKind::TimerReset { timer } = s.kind {
                if !used_timers.contains(&timer) {
                    used_timers.push(timer)
                }
            }
        });
    }
    for r in ev3_ir::check::sensor_reads(p) {
        if let SensorRead::Timer(t) = r {
            if !used_timers.contains(&t) {
                used_timers.push(t)
            }
        }
    }
    used_timers.sort();
    let mut timers = HashMap::new();
    for t in &used_timers {
        timers.insert(*t, g.alloc(4, 4));
    }
    // ---- objects: 1 = main, 2.. = threads, then subcalls
    let n_threads = p.threads.len().max(1) as u32;
    let mut funcs = HashMap::new();
    for (i, f) in p.functions.iter().enumerate() {
        funcs.insert(f.name.clone(), (n_threads + 1 + i as u32, f.params.iter().map(|pp| pp.ty).collect::<Vec<_>>()));
    }
    // which blocks draw (transitively)
    let mut draws: HashMap<String, bool> = p.functions.iter().map(|f| (f.name.clone(), draws_directly(&f.body))).collect();
    loop {
        let mut changed = false;
        for f in &p.functions {
            if draws[&f.name] {
                continue;
            }
            if ev3_ir::check::called_functions(&f.body).iter().any(|c| draws.get(c).copied().unwrap_or(false)) {
                draws.insert(f.name.clone(), true);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let first_extra = n_threads + 1 + p.functions.len() as u32;
    let cx = Ctx { prog: p, vars, timers, funcs, draws, opts, plan: text_plan(p), extras: RefCell::new(vec![]), first_extra };
    let mut objects = vec![];
    // main
    {
        let mut fx = Fx::new(&cx);
        for v in &p.vars {
            let (_, off) = cx.vars[&v.name];
            let gop = Operand::Global(off);
            match &v.init {
                Literal::Number(n) => fx.e(op::MOVEF_F, &[Float(*n as f32), gop]),
                Literal::Bool(b) => fx.e(op::MOVE8_8, &[Int(*b as i32), gop]),
                Literal::Text(s) => fx.e(op::STRINGS, &[Int(sub::string::DUPLICATE as i32), Str(s.clone()), gop]),
                Literal::NumberArray(items) => {
                    fx.e(op::ARRAY, &[Int(sub::array::CREATEF as i32), Int(items.len() as i32), gop.clone()]);
                    for (i, x) in items.iter().enumerate() {
                        fx.e(op::ARRAY_WRITE, &[gop.clone(), Int(i as i32), Float(*x as f32)]);
                    }
                }
            }
        }
        for t in &used_timers {
            fx.e(op::TIMER_READ_US, &[Operand::Global(cx.timers[t])]);
        }
        for i in 1..p.threads.len() {
            fx.e(op::OBJECT_START, &[Int(i as i32 + 1)]);
        }
        if let Some(t) = p.threads.first() {
            fx.body(&t.body);
        }
        objects.push(fx.finish("MAIN", ObjectKind::VmThread, false)?);
    }
    for (i, t) in p.threads.iter().enumerate().skip(1) {
        let mut fx = Fx::new(&cx);
        fx.body(&t.body);
        objects.push(fx.finish(&format!("THREAD{}", i + 1), ObjectKind::VmThread, false)?);
    }
    for f in &p.functions {
        let mut fx = Fx::new(&cx);
        fx.func = Some(f);
        let mut types = vec![];
        for prm in &f.params {
            let (code, size) = match prm.ty {
                Type::Number => (0x83u8, 4),
                Type::Bool => (0x80, 1),
                Type::Text => (0x84, TEXT_SIZE),
                Type::NumberArray => unreachable!(),
            };
            types.push(code);
            if code == 0x84 {
                types.push(TEXT_SIZE as u8);
            }
            let off = fx.alloc(size);
            fx.params.insert(prm.name.clone(), (prm.ty, off));
        }
        fx.body(&f.body);
        // user blocks do not update at their end (the caller becomes dirty instead)
        fx.dirty = false;
        objects.push(fx.finish(&f.name, ObjectKind::SubCall { params: types }, true)?);
    }
    // glyphs and text routines asked for above (a text routine asks for more glyphs)
    let mut i = 0;
    loop {
        let Some(e) = cx.extras.borrow().get(i).copied() else { break };
        objects.push(match e {
            Extra::Glyph(c, scale) => glyph_object(&cx, c, scale)?,
            Extra::TextRoutine(scale) => text_routine(&cx, scale)?,
        });
        i += 1;
    }
    let image = Image::new(g.next, objects);
    let bytes = image.to_bytes();
    let names = image.objects.iter().map(|o| o.name.clone()).collect();
    Ok(Compiled { image, bytes, globals: syms, objects: names, warnings: vec![] })
}
