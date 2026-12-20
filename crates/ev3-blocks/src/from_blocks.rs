//! Blockly workspace JSON -> IR.

use crate::catalog::{self, Check, Dflt, Shape};
use crate::to_blocks::param_default;
use crate::{BlockDiag, BlocksDoc, FromBlocks, Layout, Pos};
use ev3_ir::visit::{visit_program_mut, VisitorMut};
use ev3_ir::*;
use serde_json::Value;

fn ty(b: &Value) -> &str {
    b.get("type").and_then(Value::as_str).unwrap_or("")
}
fn block_id(b: &Value) -> String {
    b.get("id").and_then(Value::as_str).unwrap_or("").to_string()
}
fn field<'a>(b: &'a Value, name: &str) -> Option<&'a Value> {
    b.get("fields").and_then(|f| f.get(name))
}
fn field_str(b: &Value, name: &str) -> Option<String> {
    match field(b, name)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(v) => Some(v.to_string()),
        _ => None,
    }
}
fn next(b: &Value) -> Option<&Value> {
    b.get("next").and_then(|n| n.get("block")).filter(|v| v.is_object())
}
fn body<'a>(b: &'a Value, name: &str) -> Option<&'a Value> {
    b.get("inputs").and_then(|i| i.get(name)).and_then(|i| i.get("block")).filter(|v| v.is_object())
}
/// Lines of the block's comment icon (`[]` without icon).
fn icon_comments(b: &Value) -> Vec<String> {
    match b.get("icons").and_then(|i| i.get("comment")) {
        Some(c) => c.get("text").and_then(Value::as_str).unwrap_or("").split('\n').map(String::from).collect(),
        None => vec![],
    }
}

/// The lexer's identifier rule: a letter or `_`, then letters, digits or `_`.
pub(crate) fn valid_name(s: &str) -> bool {
    let mut cs = s.chars();
    match cs.next() {
        Some(c) if c.is_alphabetic() || c == '_' => cs.all(|c| c.is_alphanumeric() || c == '_'),
        _ => false,
    }
}

fn sanitize(s: &str) -> String {
    let mut out: String = s.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if out.chars().next().is_none_or(|c| !(c.is_alphabetic() || c == '_')) {
        out.insert(0, '_');
    }
    if check::RESERVED.contains(&out.as_str()) {
        out.push('_');
    }
    out
}

fn number_text(v: f64) -> String {
    format!("{v}")
}

/// `a, b: text, c: bool` (also full-width punctuation and Chinese type names).
pub(crate) fn parse_params(s: &str) -> Option<Vec<(String, Type)>> {
    let s = s.replace('，', ",").replace('：', ":");
    if s.trim().is_empty() {
        return Some(vec![]);
    }
    s.split(',')
        .map(|part| {
            let (name, t) = match part.split_once(':') {
                Some((n, t)) => (n.trim(), t.trim()),
                None => (part.trim(), "number"),
            };
            let ty = match t {
                "number" | "數字" => Type::Number,
                "text" | "文字" => Type::Text,
                "bool" | "真假值" | "是非" => Type::Bool,
                _ => return None,
            };
            (!name.is_empty()).then(|| (name.to_string(), ty))
        })
        .collect()
}

/// `1, 2, 3` (optionally in brackets; full-width commas allowed).
pub(crate) fn parse_list(s: &str) -> Option<Vec<f64>> {
    let s = s.replace('，', ",");
    let mut t = s.trim();
    if let Some(inner) = t.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
        t = inner.trim();
    }
    if t.is_empty() {
        return Some(vec![]);
    }
    t.split(',').map(|x| x.trim().parse::<f64>().ok().filter(|v| v.is_finite())).collect()
}

struct Cx {
    /// Provisional id (index + 1) -> Blockly id.
    prov: Vec<String>,
    diags: Vec<BlockDiag>,
}

impl Cx {
    fn id(&mut self, blockly: &str) -> BlockId {
        self.prov.push(blockly.to_string());
        BlockId(self.prov.len() as u32)
    }
    fn diag(&mut self, b: &Value, severity: &str, key: &str, args: Vec<(&str, String)>) {
        self.diags.push(BlockDiag {
            block_id: block_id(b),
            severity: severity.into(),
            key: key.into(),
            args: args.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        });
    }

    fn name(&mut self, b: &Value, raw: &str) -> String {
        if raw.is_empty() {
            self.diag(b, "error", "blocks.empty_name", vec![]);
            "_".into()
        } else if valid_name(raw) && !check::RESERVED.contains(&raw) {
            raw.to_string()
        } else {
            self.diag(b, "error", "blocks.bad_name", vec![("name", raw.to_string())]);
            sanitize(raw)
        }
    }
    fn name_field(&mut self, b: &Value, f: &str) -> String {
        let raw = field_str(b, f).unwrap_or_default();
        self.name(b, &raw)
    }

    fn number_field(&mut self, b: &Value, f: &str) -> f64 {
        match field(b, f) {
            None => 0.0,
            Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
            Some(v) => {
                let s = match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                match s.trim().parse::<f64>() {
                    Ok(x) if x.is_finite() => x,
                    _ => {
                        self.diag(b, "error", "blocks.bad_number", vec![("text", s)]);
                        0.0
                    }
                }
            }
        }
    }

    /// Dropdown value mapped through `opts`; absent -> `dflt`, unknown -> `dflt` + diagnostic.
    fn choice<T: Copy>(&mut self, b: &Value, f: &str, opts: &[(&str, T)], dflt: T) -> T {
        match field_str(b, f) {
            None => dflt,
            Some(v) => match opts.iter().find(|o| o.0 == v) {
                Some(o) => o.1,
                None => {
                    self.diag(b, "error", "blocks.bad_field", vec![("value", v)]);
                    dflt
                }
            },
        }
    }
    /// Numeric dropdown (sensor port, timer, font): any 0..255 value is kept (the checker
    /// reports out-of-range values).
    fn small_int(&mut self, b: &Value, f: &str, dflt: u8) -> u8 {
        match field_str(b, f) {
            None => dflt,
            Some(v) => match v.trim().parse::<u8>() {
                Ok(x) => x,
                Err(_) => {
                    self.diag(b, "error", "blocks.bad_field", vec![("value", v)]);
                    dflt
                }
            },
        }
    }
    fn motor_port(&mut self, b: &Value, f: &str) -> MotorPort {
        self.choice(b, f, &[("A", MotorPort::A), ("B", MotorPort::B), ("C", MotorPort::C), ("D", MotorPort::D)], MotorPort::B)
    }
    fn unit(&mut self, b: &Value) -> Unit {
        self.choice(b, "UNIT", &[("ROTATIONS", Unit::Rotations), ("DEGREES", Unit::Degrees), ("SECONDS", Unit::Seconds)], Unit::Rotations)
    }
    fn brake(&mut self, b: &Value) -> bool {
        self.choice(b, "END", &[("BRAKE", true), ("COAST", false)], true)
    }
    fn invert(&mut self, b: &Value) -> bool {
        self.choice(b, "COLOR", &[("BLACK", false), ("WHITE", true)], false)
    }
    fn fill(&mut self, b: &Value) -> bool {
        self.choice(b, "FILL", &[("OUTLINE", false), ("FILL", true)], false)
    }
    fn boolean(&mut self, b: &Value, f: &str) -> bool {
        self.choice(b, f, &[("TRUE", true), ("FALSE", false)], false)
    }

    // -------------------------------------------------------------- expressions

    fn default_expr(&mut self, owner: &Value, d: Option<(Check, Dflt)>) -> Expr {
        let kind = match d {
            Some((_, Dflt::Num(v))) => ExprKind::Number(v),
            Some((_, Dflt::Text(t))) => ExprKind::Text(t.to_string()),
            Some((Check::Boolean, Dflt::None)) => ExprKind::Bool(false),
            _ => ExprKind::Number(0.0),
        };
        let id = self.id(&block_id(owner));
        Expr { id, span: Span::default(), kind }
    }

    fn input(&mut self, b: &Value, name: &str) -> Expr {
        let d = catalog::spec(ty(b)).and_then(|s| s.input(name));
        self.input_d(b, name, d)
    }

    fn input_d(&mut self, b: &Value, name: &str, d: Option<(Check, Dflt)>) -> Expr {
        let inp = b.get("inputs").and_then(|i| i.get(name));
        let target = inp
            .and_then(|i| i.get("block"))
            .filter(|v| v.is_object())
            .or_else(|| inp.and_then(|i| i.get("shadow")).filter(|v| v.is_object()));
        match target {
            Some(t) => self.expr(t, d),
            None => {
                let e = self.default_expr(b, d);
                let shown = match &e.kind {
                    ExprKind::Number(v) => number_text(*v),
                    ExprKind::Text(t) => format!("\"{t}\""),
                    ExprKind::Bool(_) => "False".into(),
                    _ => String::new(),
                };
                self.diag(b, "error", "blocks.empty_input", vec![("input", name.to_string()), ("value", shown)]);
                e
            }
        }
    }

    fn bin(&mut self, b: &Value, op: BinOp) -> ExprKind {
        let lhs = self.input(b, "A");
        let rhs = self.input(b, "B");
        ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) }
    }

    fn expr(&mut self, b: &Value, d: Option<(Check, Dflt)>) -> Expr {
        let id = self.id(&block_id(b));
        let kind = match ty(b) {
            "ev3_number" => ExprKind::Number(self.number_field(b, "NUM")),
            "ev3_text" => ExprKind::Text(field_str(b, "TEXT").unwrap_or_default()),
            "ev3_bool" => ExprKind::Bool(self.boolean(b, "BOOL")),
            "ev3_var" => ExprKind::Var(self.name_field(b, "VAR")),
            "ev3_list_item" => {
                let var = self.name_field(b, "VAR");
                ExprKind::Index { var, index: Box::new(self.input(b, "INDEX")) }
            }
            "ev3_list_length" => ExprKind::Length { var: self.name_field(b, "VAR") },
            "ev3_negate" => ExprKind::Unary { op: UnOp::Neg, arg: Box::new(self.input(b, "X")) },
            "ev3_not" => ExprKind::Unary { op: UnOp::Not, arg: Box::new(self.input(b, "X")) },
            "ev3_arith" => {
                let op = self.choice(
                    b,
                    "OP",
                    &[
                        ("ADD", BinOp::Add),
                        ("SUB", BinOp::Sub),
                        ("MUL", BinOp::Mul),
                        ("DIV", BinOp::Div),
                        ("MOD", BinOp::Mod),
                        ("POW", BinOp::Pow),
                    ],
                    BinOp::Add,
                );
                self.bin(b, op)
            }
            "ev3_join" => self.bin(b, BinOp::Add),
            "ev3_compare" => {
                let op = self.choice(
                    b,
                    "OP",
                    &[
                        ("LT", BinOp::Lt),
                        ("LE", BinOp::Le),
                        ("GT", BinOp::Gt),
                        ("GE", BinOp::Ge),
                        ("EQ", BinOp::Eq),
                        ("NE", BinOp::Ne),
                    ],
                    BinOp::Lt,
                );
                self.bin(b, op)
            }
            "ev3_logic" => {
                let op = self.choice(b, "OP", &[("AND", BinOp::And), ("OR", BinOp::Or)], BinOp::And);
                self.bin(b, op)
            }
            "ev3_math" => {
                let names: Vec<(&str, MathFunc)> =
                    MathFunc::ALL.iter().filter(|f| f.arity() == 1).map(|f| (f.name(), *f)).collect();
                let func = self.choice(b, "FUNC", &names, MathFunc::Abs);
                ExprKind::Func { func, args: vec![self.input(b, "X")] }
            }
            "ev3_minmax" => {
                let func = self.choice(b, "FUNC", &[("min", MathFunc::Min), ("max", MathFunc::Max)], MathFunc::Min);
                ExprKind::Func { func, args: vec![self.input(b, "A"), self.input(b, "B")] }
            }
            "ev3_random" => ExprKind::Func { func: MathFunc::Random, args: vec![self.input(b, "LO"), self.input(b, "HI")] },
            "ev3_touch" => ExprKind::Sensor(SensorRead::Touch(self.small_int(b, "PORT", 1))),
            "ev3_color" => {
                let p = self.small_int(b, "PORT", 3);
                let m = self.choice(
                    b,
                    "MODE",
                    &[("COLOR", ColorMode::Color), ("REFLECTED", ColorMode::Reflected), ("AMBIENT", ColorMode::Ambient)],
                    ColorMode::Color,
                );
                ExprKind::Sensor(SensorRead::Color(p, m))
            }
            "ev3_ultrasonic" => {
                let p = self.small_int(b, "PORT", 4);
                let m = self.choice(b, "MODE", &[("CM", UltrasonicMode::Cm), ("INCHES", UltrasonicMode::Inches)], UltrasonicMode::Cm);
                ExprKind::Sensor(SensorRead::Ultrasonic(p, m))
            }
            "ev3_gyro" => {
                let p = self.small_int(b, "PORT", 2);
                let m = self.choice(b, "MODE", &[("ANGLE", GyroMode::Angle), ("RATE", GyroMode::Rate)], GyroMode::Angle);
                ExprKind::Sensor(SensorRead::Gyro(p, m))
            }
            "ev3_infrared" => ExprKind::Sensor(SensorRead::InfraredProximity(self.small_int(b, "PORT", 4))),
            "ev3_button" => {
                let names: Vec<(&str, Button)> = Button::ALL.iter().map(|x| (x.name(), *x)).collect();
                ExprKind::Sensor(SensorRead::Button(self.choice(b, "BUTTON", &names, Button::Center)))
            }
            "ev3_button_id" => ExprKind::Sensor(SensorRead::ButtonId),
            "ev3_timer" => ExprKind::Sensor(SensorRead::Timer(self.small_int(b, "TIMER", 1))),
            "ev3_motor_read" => {
                let p = self.motor_port(b, "PORT");
                let m = self.choice(
                    b,
                    "MODE",
                    &[
                        ("DEGREES", MotorReading::Degrees),
                        ("ROTATIONS", MotorReading::Rotations),
                        ("SPEED", MotorReading::Speed),
                    ],
                    MotorReading::Degrees,
                );
                ExprKind::Sensor(SensorRead::Motor(p, m))
            }
            other => {
                let key = if catalog::spec(other).is_some() { "blocks.misplaced" } else { "blocks.unknown_block" };
                self.diag(b, "error", key, vec![("type", other.to_string())]);
                return self.default_expr(b, d);
            }
        };
        Expr { id, span: Span::default(), kind }
    }

    // -------------------------------------------------------------- statements

    fn chain(&mut self, first: Option<&Value>) -> Vec<Stmt> {
        let mut out = vec![];
        let mut cur = first;
        while let Some(b) = cur {
            self.stmt(b, &mut out);
            cur = next(b);
        }
        out
    }

    fn stmt(&mut self, b: &Value, out: &mut Vec<Stmt>) {
        let bid = block_id(b);
        let t = ty(b);
        let is_stmt = catalog::spec(t).is_some_and(|s| s.shape == Shape::Stmt);
        if !is_stmt {
            let key = if catalog::spec(t).is_some() { "blocks.misplaced" } else { "blocks.unknown_block" };
            self.diag(b, "warning", key, vec![("type", t.to_string())]);
            return;
        }
        if b.get("icons").and_then(|i| i.get("comment")).is_some() {
            self.diag(b, "warning", "blocks.comment_ignored", vec![]);
        }
        let id = self.id(&bid);
        let kind = match t {
            "ev3_comment" => {
                let text = field_str(b, "TEXT").unwrap_or_default();
                let mut lines = text.split('\n');
                let first = lines.next().unwrap_or("").to_string();
                out.push(Stmt { id, span: Span::default(), kind: StmtKind::Comment(first) });
                for l in lines {
                    let id = self.id(&bid);
                    out.push(Stmt { id, span: Span::default(), kind: StmtKind::Comment(l.to_string()) });
                }
                return;
            }
            "ev3_set" => {
                let var = self.name_field(b, "VAR");
                StmtKind::Set { var, value: self.input(b, "VALUE") }
            }
            "ev3_change" => {
                let var = self.name_field(b, "VAR");
                let bin_id = self.id(&bid);
                let var_id = self.id(&bid);
                let rhs = self.input(b, "VALUE");
                let lhs = Expr { id: var_id, span: Span::default(), kind: ExprKind::Var(var.clone()) };
                let value = Expr {
                    id: bin_id,
                    span: Span::default(),
                    kind: ExprKind::Binary { op: BinOp::Add, lhs: Box::new(lhs), rhs: Box::new(rhs) },
                };
                StmtKind::Set { var, value }
            }
            "ev3_list_set" => {
                let var = self.name_field(b, "VAR");
                let index = self.input(b, "INDEX");
                StmtKind::SetIndex { var, index, value: self.input(b, "VALUE") }
            }
            "ev3_list_append" => {
                let var = self.name_field(b, "VAR");
                StmtKind::Append { var, value: self.input(b, "VALUE") }
            }
            "ev3_if" | "ev3_if_else" => {
                let cond = self.input(b, "COND");
                let then_body = self.chain(body(b, "DO"));
                let else_body = if t == "ev3_if_else" { self.chain(body(b, "ELSE")) } else { vec![] };
                StmtKind::If { cond, then_body, else_body }
            }
            "ev3_repeat" => {
                let count = self.input(b, "COUNT");
                StmtKind::Repeat { count, body: self.chain(body(b, "DO")) }
            }
            "ev3_forever" => StmtKind::Forever { body: self.chain(body(b, "DO")) },
            "ev3_while" => {
                let cond = self.input(b, "COND");
                StmtKind::While { cond, body: self.chain(body(b, "DO")) }
            }
            "ev3_repeat_until" => {
                let cond = self.input(b, "COND");
                StmtKind::RepeatUntil { cond, body: self.chain(body(b, "DO")) }
            }
            "ev3_break" => StmtKind::Break,
            "ev3_stop" => StmtKind::Stop,
            "ev3_wait" => StmtKind::Wait(Wait::Seconds(self.input(b, "SECONDS"))),
            "ev3_wait_until" => StmtKind::Wait(Wait::Until(self.input(b, "COND"))),
            "ev3_motor_on" | "ev3_motor_raw" | "ev3_motor_on_for" | "ev3_motor_off" | "ev3_motor_reset" => {
                let kind = self.choice(b, "KIND", &[("LARGE", MotorKind::Large), ("MEDIUM", MotorKind::Medium)], MotorKind::Large);
                let port = self.motor_port(b, "PORT");
                let action = match t {
                    "ev3_motor_on" => MotorAction::On { power: self.input(b, "POWER") },
                    "ev3_motor_raw" => MotorAction::Raw { power: self.input(b, "POWER") },
                    "ev3_motor_on_for" => {
                        let power = self.input(b, "POWER");
                        let amount = self.input(b, "AMOUNT");
                        MotorAction::OnFor { power, amount, unit: self.unit(b), brake: self.brake(b) }
                    }
                    "ev3_motor_off" => MotorAction::Off { brake: self.brake(b) },
                    _ => MotorAction::ResetRotation,
                };
                StmtKind::Motor(MotorCmd { kind, port, action })
            }
            "ev3_tank_on" | "ev3_tank_on_for" | "ev3_tank_off" | "ev3_steer_on" | "ev3_steer_on_for" | "ev3_steer_off" => {
                let tank = t.starts_with("ev3_tank");
                let left = self.motor_port(b, "LEFT");
                let right = self.motor_port(b, "RIGHT");
                let (na, nb) = if tank { ("POWER_L", "POWER_R") } else { ("STEERING", "POWER") };
                let action = if t.ends_with("_on") {
                    let a = self.input(b, na);
                    MoveAction::On { a, b: self.input(b, nb) }
                } else if t.ends_with("_on_for") {
                    let a = self.input(b, na);
                    let bb = self.input(b, nb);
                    let amount = self.input(b, "AMOUNT");
                    MoveAction::OnFor { a, b: bb, amount, unit: self.unit(b), brake: self.brake(b) }
                } else {
                    MoveAction::Off { brake: self.brake(b) }
                };
                let style = if tank { MoveStyle::Tank } else { MoveStyle::Steer };
                StmtKind::Move(MoveCmd { style, left, right, action })
            }
            "ev3_screen_clear" => StmtKind::Screen(ScreenCmd::Clear),
            "ev3_screen_update" => StmtKind::Screen(ScreenCmd::Update),
            "ev3_screen_text" => {
                let x = self.input(b, "X");
                let y = self.input(b, "Y");
                let value = self.input(b, "VALUE");
                let font = self.small_int(b, "FONT", 0);
                StmtKind::Screen(ScreenCmd::Text { value, x, y, font, invert: self.invert(b) })
            }
            "ev3_screen_line" => {
                let x1 = self.input(b, "X1");
                let y1 = self.input(b, "Y1");
                let x2 = self.input(b, "X2");
                let y2 = self.input(b, "Y2");
                StmtKind::Screen(ScreenCmd::Line { x1, y1, x2, y2, invert: self.invert(b) })
            }
            "ev3_screen_rect" => {
                let x = self.input(b, "X");
                let y = self.input(b, "Y");
                let w = self.input(b, "W");
                let h = self.input(b, "H");
                let style = DrawStyle { invert: self.invert(b), fill: self.fill(b) };
                StmtKind::Screen(ScreenCmd::Rect { x, y, w, h, style })
            }
            "ev3_screen_circle" => {
                let x = self.input(b, "X");
                let y = self.input(b, "Y");
                let r = self.input(b, "R");
                let style = DrawStyle { invert: self.invert(b), fill: self.fill(b) };
                StmtKind::Screen(ScreenCmd::Circle { x, y, r, style })
            }
            "ev3_screen_image" => {
                let name = self.name_field(b, "NAME");
                let x = self.input(b, "X");
                let y = self.input(b, "Y");
                StmtKind::Screen(ScreenCmd::Image { name, x, y, invert: self.invert(b) })
            }
            "ev3_screen_pixel" => {
                let x = self.input(b, "X");
                let y = self.input(b, "Y");
                StmtKind::Screen(ScreenCmd::Pixel { x, y, invert: self.invert(b) })
            }
            "ev3_sound_tone" => {
                let freq = self.input(b, "FREQ");
                let seconds = self.input(b, "SECONDS");
                let volume = self.input(b, "VOLUME");
                let wait = self.choice(b, "WAIT", &[("WAIT", true), ("NOWAIT", false)], true);
                StmtKind::Sound(SoundCmd::Tone { freq, seconds, volume, wait })
            }
            "ev3_sound_stop" => StmtKind::Sound(SoundCmd::Stop),
            "ev3_light" => {
                let color = self.choice(
                    b,
                    "COLOR",
                    &[
                        ("GREEN", Some(LightColor::Green)),
                        ("ORANGE", Some(LightColor::Orange)),
                        ("RED", Some(LightColor::Red)),
                        ("OFF", None),
                    ],
                    Some(LightColor::Green),
                );
                let pulse = self.choice(b, "MODE", &[("STEADY", false), ("PULSE", true)], false);
                StmtKind::Light { color, pulse }
            }
            "ev3_timer_reset" => StmtKind::TimerReset { timer: self.small_int(b, "TIMER", 1) },
            "ev3_gyro_reset" => StmtKind::GyroReset { port: self.small_int(b, "PORT", 2) },
            "ev3_call" => {
                let extra = b.get("extraState").cloned().unwrap_or(Value::Null);
                let raw = extra.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                let name = self.name(b, &raw);
                let params = extra.get("params").and_then(Value::as_array).cloned().unwrap_or_default();
                let args = params
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let t = match p.get("type").and_then(Value::as_str) {
                            Some("text") => Type::Text,
                            Some("bool") => Type::Bool,
                            _ => Type::Number,
                        };
                        let check = if t == Type::Bool { Check::Boolean } else { Check::Any };
                        self.input_d(b, &format!("ARG{i}"), Some((check, param_default(t))))
                    })
                    .collect();
                StmtKind::Call { name, args }
            }
            "ev3_unsupported" => {
                let extra = b.get("extraState");
                let s = |k: &str| extra.and_then(|e| e.get(k)).and_then(Value::as_str).unwrap_or("").to_string();
                StmtKind::Unsupported { target: s("target"), xml: s("xml") }
            }
            other => {
                self.diag(b, "warning", "blocks.unknown_block", vec![("type", other.to_string())]);
                return;
            }
        };
        out.push(Stmt { id, span: Span::default(), kind });
    }

    fn image_decl(&mut self, b: &Value) -> ImageDecl {
        let id = self.id(&block_id(b));
        let name = self.name_field(b, "NAME");
        let raw = field_str(b, "VALUE").unwrap_or_default();
        let mut im = ImageDecl::from_literal(&name, &raw).unwrap_or_else(|| {
            self.diag(b, "error", "blocks.bad_image", vec![("text", raw.clone())]);
            ImageDecl::from_literal(&name, "1x1:1").unwrap()
        });
        im.id = id;
        im.comments = icon_comments(b);
        im
    }

    fn decl(&mut self, b: &Value) -> Option<VarDecl> {
        let t = ty(b);
        if !matches!(t, "ev3_decl_number" | "ev3_decl_text" | "ev3_decl_bool" | "ev3_decl_list") {
            self.diag(b, "warning", "blocks.misplaced", vec![("type", t.to_string())]);
            return None;
        }
        let id = self.id(&block_id(b));
        let name = self.name_field(b, "NAME");
        let init = match t {
            "ev3_decl_number" => Literal::Number(self.number_field(b, "VALUE")),
            "ev3_decl_text" => Literal::Text(field_str(b, "VALUE").unwrap_or_default()),
            "ev3_decl_bool" => Literal::Bool(self.boolean(b, "VALUE")),
            _ => {
                let raw = field_str(b, "VALUE").unwrap_or_default();
                match parse_list(&raw) {
                    Some(xs) => Literal::NumberArray(xs),
                    None => {
                        self.diag(b, "error", "blocks.bad_list", vec![("text", raw)]);
                        Literal::NumberArray(vec![])
                    }
                }
            }
        };
        Some(VarDecl { id, span: Span::default(), name, init, comments: icon_comments(b) })
    }

    fn function(&mut self, b: &Value) -> Function {
        let id = self.id(&block_id(b));
        let name = self.name_field(b, "NAME");
        let raw = field_str(b, "PARAMS").unwrap_or_default();
        let params = match parse_params(&raw) {
            Some(ps) => ps.into_iter().map(|(n, ty)| Param { name: self.name(b, &n), ty }).collect(),
            None => {
                self.diag(b, "error", "blocks.bad_params", vec![("text", raw)]);
                vec![]
            }
        };
        let body = self.chain(next(b));
        Function { id, span: Span::default(), name, params, body, comments: icon_comments(b) }
    }
}

/// Assigns final pre-order ids (the order of `Program::renumber`) and records final id ->
/// Blockly id.
struct Remap<'a> {
    prov: &'a [String],
    n: u32,
    map: Vec<(u32, String)>,
}

impl Remap<'_> {
    fn assign(&mut self, id: &mut BlockId) {
        self.n += 1;
        if let Some(b) = id.0.checked_sub(1).and_then(|i| self.prov.get(i as usize)) {
            if !b.is_empty() {
                self.map.push((self.n, b.clone()));
            }
        }
        *id = BlockId(self.n);
    }
}

impl VisitorMut for Remap<'_> {
    fn stmt(&mut self, s: &mut Stmt) {
        self.assign(&mut s.id)
    }
    fn expr(&mut self, e: &mut Expr) {
        self.assign(&mut e.id)
    }
    fn var(&mut self, d: &mut VarDecl) {
        self.assign(&mut d.id)
    }
    fn image(&mut self, d: &mut ImageDecl) {
        self.assign(&mut d.id)
    }
    fn function(&mut self, f: &mut Function) {
        self.assign(&mut f.id)
    }
    fn thread(&mut self, t: &mut Thread) {
        self.assign(&mut t.id)
    }
}

/// Blockly's `collapsed` flag of a block.
fn collapsed(b: &Value) -> bool {
    b.get("collapsed").and_then(Value::as_bool).unwrap_or(false)
}

fn pos(b: &Value) -> Pos {
    Pos { x: b.get("x").and_then(Value::as_f64).unwrap_or(0.0), y: b.get("y").and_then(Value::as_f64).unwrap_or(0.0) }
}

pub fn blocks_to_program(doc: &BlocksDoc) -> FromBlocks {
    let mut cx = Cx { prov: vec![], diags: vec![] };
    let mut layout = Layout::default();
    let mut main: Option<Thread> = None;
    let mut others: Vec<(Thread, Pos, bool)> = vec![];
    let mut vars: Vec<VarDecl> = vec![];
    let mut images: Vec<ImageDecl> = vec![];
    let mut functions: Vec<Function> = vec![];
    let empty = vec![];
    let tops = doc
        .workspace
        .get("blocks")
        .and_then(|b| b.get("blocks"))
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    for top in tops {
        match ty(top) {
            t @ ("ev3_main" | "ev3_thread") => {
                let id = cx.id(&block_id(top));
                let body = cx.chain(next(top));
                let th = Thread { id, span: Span::default(), body, comments: icon_comments(top) };
                if t == "ev3_main" && main.is_none() {
                    main = Some(th);
                    layout.stacks.insert("main".into(), pos(top));
                    if collapsed(top) {
                        layout.collapsed.insert("main".into());
                    }
                } else {
                    others.push((th, pos(top), collapsed(top)));
                }
            }
            "ev3_def" => {
                let f = cx.function(top);
                let key = format!("def:{}", f.name);
                if collapsed(top) && !layout.stacks.contains_key(&key) {
                    layout.collapsed.insert(key.clone());
                }
                layout.stacks.entry(key).or_insert(pos(top));
                functions.push(f);
            }
            "ev3_vars" => {
                if collapsed(top) && !layout.stacks.contains_key("vars") {
                    layout.collapsed.insert("vars".into());
                }
                layout.stacks.entry("vars".into()).or_insert(pos(top));
                let mut cur = next(top);
                while let Some(b) = cur {
                    if ty(b) == "ev3_decl_image" {
                        images.push(cx.image_decl(b));
                    } else if let Some(d) = cx.decl(b) {
                        vars.push(d);
                    }
                    cur = next(b);
                }
            }
            _ => cx.diag(top, "warning", "blocks.loose", vec![]),
        }
    }
    let mut threads = vec![main.unwrap_or_else(|| Thread { id: cx.id(""), ..Thread::default() })];
    for (i, (t, p, c)) in others.into_iter().enumerate() {
        layout.stacks.insert(format!("thread:{}", i + 1), p);
        if c {
            layout.collapsed.insert(format!("thread:{}", i + 1));
        }
        threads.push(t);
    }
    let mut program = Program {
        name: doc.name.clone(),
        vars,
        images,
        functions,
        threads,
        trailing_comments: doc.trailing_comments.clone(),
    };
    let mut remap = Remap { prov: &cx.prov, n: 0, map: vec![] };
    visit_program_mut(&mut program, &mut remap);
    let id_map = remap.map;
    FromBlocks { program, id_map, diagnostics: cx.diags, layout }
}
