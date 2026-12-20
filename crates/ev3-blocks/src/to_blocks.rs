//! IR -> Blockly workspace JSON.

use crate::catalog::{self, default_shadow, Dflt};
use crate::{BlocksDoc, Layout};
use ev3_ir::*;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// JSON number: integers without a fraction (as Blockly writes them), other values as f64.
pub(crate) fn num_json(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9.0e15 && !(v == 0.0 && v.is_sign_negative()) {
        json!(v as i64)
    } else {
        serde_json::Number::from_f64(v).map(Value::Number).unwrap_or(json!(0))
    }
}

pub(crate) fn bid(id: BlockId) -> String {
    format!("b{}", id.0)
}

/// Text of a parameter list as typed into the def block: `a, b: text, c: bool`.
pub(crate) fn params_text(ps: &[Param]) -> String {
    ps.iter()
        .map(|p| if p.ty == Type::Number { p.name.clone() } else { format!("{}: {}", p.name, p.ty.keyword()) })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Text of a number list as typed into the list declaration: `1, 2, 3`.
pub(crate) fn list_text(xs: &[f64]) -> String {
    xs.iter().map(|v| format!("{v}")).collect::<Vec<_>>().join(", ")
}

fn type_name(t: Type) -> &'static str {
    match t {
        Type::Number => "number",
        Type::Text => "text",
        Type::Bool => "bool",
        Type::NumberArray => "list",
    }
}

/// A block under construction.
struct Blk(Map<String, Value>);

impl Blk {
    fn new(ty: &str, id: &str) -> Self {
        let mut m = Map::new();
        m.insert("type".into(), json!(ty));
        m.insert("id".into(), json!(id));
        Blk(m)
    }
    fn field(mut self, name: &str, v: impl Into<Value>) -> Self {
        self.0.entry("fields").or_insert_with(|| json!({}))[name] = v.into();
        self
    }
    fn input(mut self, name: &str, v: Value) -> Self {
        self.0.entry("inputs").or_insert_with(|| json!({}))[name] = v;
        self
    }
    fn body(self, name: &str, chain: Option<Value>) -> Self {
        match chain {
            Some(c) => self.input(name, json!({ "block": c })),
            None => self,
        }
    }
    fn extra(mut self, v: Value) -> Self {
        self.0.insert("extraState".into(), v);
        self
    }
    fn comments(mut self, lines: &[String]) -> Self {
        if !lines.is_empty() {
            self.0.insert(
                "icons".into(),
                json!({"comment": {"text": lines.join("\n"), "pinned": false, "height": 80, "width": 200}}),
            );
        }
        self
    }
    fn done(self) -> Value {
        Value::Object(self.0)
    }
}

fn link(blocks: Vec<Value>) -> Option<Value> {
    let mut next: Option<Value> = None;
    for mut b in blocks.into_iter().rev() {
        if let Some(n) = next.take() {
            b["next"] = json!({ "block": n });
        }
        next = Some(b);
    }
    next
}

fn kind(k: MotorKind) -> &'static str {
    match k {
        MotorKind::Large => "LARGE",
        MotorKind::Medium => "MEDIUM",
    }
}
fn port(p: MotorPort) -> String {
    p.letter().to_string()
}
fn unit(u: Unit) -> &'static str {
    match u {
        Unit::Rotations => "ROTATIONS",
        Unit::Degrees => "DEGREES",
        Unit::Seconds => "SECONDS",
    }
}
fn end(brake: bool) -> &'static str {
    if brake {
        "BRAKE"
    } else {
        "COAST"
    }
}
fn colour(invert: bool) -> &'static str {
    if invert {
        "WHITE"
    } else {
        "BLACK"
    }
}
fn fill(f: bool) -> &'static str {
    if f {
        "FILL"
    } else {
        "OUTLINE"
    }
}
fn boolv(b: bool) -> &'static str {
    if b {
        "TRUE"
    } else {
        "FALSE"
    }
}

pub(crate) struct ToBlocks<'a> {
    p: &'a Program,
    scope: Scope<'a>,
    /// IR id -> Blockly id.
    pub ids: Vec<(u32, String)>,
}

impl<'a> ToBlocks<'a> {
    pub fn new(p: &'a Program) -> Self {
        ToBlocks { p, scope: Scope::new(p), ids: vec![] }
    }

    fn map(&mut self, id: BlockId, b: &str) {
        self.ids.push((id.0, b.to_string()));
    }

    fn chain(&mut self, body: &[Stmt]) -> Option<Value> {
        let blocks: Vec<Value> = body.iter().map(|s| self.stmt(s)).collect();
        link(blocks)
    }

    /// Value input: literals become shadows; anything else is a block over a default shadow.
    fn input(&mut self, e: &Expr, dflt: Dflt) -> Value {
        match &e.kind {
            ExprKind::Number(v) => {
                let id = bid(e.id);
                self.map(e.id, &id);
                json!({"shadow": {"type": "ev3_number", "id": id, "fields": {"NUM": num_json(*v)}}})
            }
            ExprKind::Text(t) => {
                let id = bid(e.id);
                self.map(e.id, &id);
                json!({"shadow": {"type": "ev3_text", "id": id, "fields": {"TEXT": t}}})
            }
            _ => {
                let mut v = json!({ "block": self.expr(e) });
                if let Some(sh) = default_shadow(dflt) {
                    v["shadow"] = sh;
                }
                v
            }
        }
    }

    /// Adds value input `name` of block type `ty` (default shadow from the catalog).
    fn inp(&mut self, b: Blk, name: &str, e: &Expr) -> Blk {
        let ty = b.0["type"].as_str().unwrap_or("").to_string();
        let dflt = catalog::spec(&ty).and_then(|s| s.input(name)).map(|x| x.1).unwrap_or(Dflt::None);
        let v = self.input(e, dflt);
        b.input(name, v)
    }

    fn is_number_var(&self, name: &str) -> bool {
        self.scope.lookup(name) == Some(Type::Number)
    }

    pub fn stmt(&mut self, s: &Stmt) -> Value {
        let id = bid(s.id);
        self.map(s.id, &id);
        let b = |ty: &str| Blk::new(ty, &id);
        let blk = match &s.kind {
            StmtKind::Comment(t) => b("ev3_comment").field("TEXT", t.as_str()),
            StmtKind::Set { var, value } => match &value.kind {
                // `x = x + e` on a number variable -> "change x by e"
                ExprKind::Binary { op: BinOp::Add, lhs, rhs }
                    if matches!(&lhs.kind, ExprKind::Var(v) if v == var) && self.is_number_var(var) =>
                {
                    self.map(value.id, &id);
                    self.map(lhs.id, &id);
                    let blk = b("ev3_change").field("VAR", var.as_str());
                    self.inp(blk, "VALUE", rhs)
                }
                _ => {
                    let blk = b("ev3_set").field("VAR", var.as_str());
                    self.inp(blk, "VALUE", value)
                }
            },
            StmtKind::SetIndex { var, index, value } => {
                let blk = b("ev3_list_set").field("VAR", var.as_str());
                let blk = self.inp(blk, "INDEX", index);
                self.inp(blk, "VALUE", value)
            }
            StmtKind::Append { var, value } => {
                let blk = b("ev3_list_append").field("VAR", var.as_str());
                self.inp(blk, "VALUE", value)
            }
            StmtKind::If { cond, then_body, else_body } => {
                let ty = if else_body.is_empty() { "ev3_if" } else { "ev3_if_else" };
                let blk = self.inp(b(ty), "COND", cond);
                let t = self.chain(then_body);
                let blk = blk.body("DO", t);
                if else_body.is_empty() {
                    blk
                } else {
                    let e = self.chain(else_body);
                    blk.body("ELSE", e)
                }
            }
            StmtKind::Repeat { count, body } => {
                let blk = self.inp(b("ev3_repeat"), "COUNT", count);
                let c = self.chain(body);
                blk.body("DO", c)
            }
            StmtKind::Forever { body } => {
                let c = self.chain(body);
                b("ev3_forever").body("DO", c)
            }
            StmtKind::While { cond, body } => {
                let blk = self.inp(b("ev3_while"), "COND", cond);
                let c = self.chain(body);
                blk.body("DO", c)
            }
            StmtKind::RepeatUntil { cond, body } => {
                let blk = self.inp(b("ev3_repeat_until"), "COND", cond);
                let c = self.chain(body);
                blk.body("DO", c)
            }
            StmtKind::Break => b("ev3_break"),
            StmtKind::Wait(Wait::Seconds(e)) => self.inp(b("ev3_wait"), "SECONDS", e),
            StmtKind::Wait(Wait::Until(e)) => self.inp(b("ev3_wait_until"), "COND", e),
            StmtKind::Motor(m) => {
                let mk = |ty: &str| b(ty).field("KIND", kind(m.kind)).field("PORT", port(m.port));
                match &m.action {
                    MotorAction::On { power } => self.inp(mk("ev3_motor_on"), "POWER", power),
                    MotorAction::Raw { power } => self.inp(mk("ev3_motor_raw"), "POWER", power),
                    MotorAction::OnFor { power, amount, unit: u, brake } => {
                        let blk = mk("ev3_motor_on_for").field("UNIT", unit(*u)).field("END", end(*brake));
                        let blk = self.inp(blk, "POWER", power);
                        self.inp(blk, "AMOUNT", amount)
                    }
                    MotorAction::Off { brake } => mk("ev3_motor_off").field("END", end(*brake)),
                    MotorAction::ResetRotation => mk("ev3_motor_reset"),
                }
            }
            StmtKind::Move(m) => {
                let tank = m.style == MoveStyle::Tank;
                let mk = |suffix: &str| {
                    let ty = format!("{}_{suffix}", if tank { "ev3_tank" } else { "ev3_steer" });
                    b(&ty).field("LEFT", port(m.left)).field("RIGHT", port(m.right))
                };
                let (na, nb) = if tank { ("POWER_L", "POWER_R") } else { ("STEERING", "POWER") };
                match &m.action {
                    MoveAction::On { a, b: bb } => {
                        let blk = self.inp(mk("on"), na, a);
                        self.inp(blk, nb, bb)
                    }
                    MoveAction::OnFor { a, b: bb, amount, unit: u, brake } => {
                        let blk = mk("on_for").field("UNIT", unit(*u)).field("END", end(*brake));
                        let blk = self.inp(blk, na, a);
                        let blk = self.inp(blk, nb, bb);
                        self.inp(blk, "AMOUNT", amount)
                    }
                    MoveAction::Off { brake } => mk("off").field("END", end(*brake)),
                }
            }
            StmtKind::Screen(sc) => match sc {
                ScreenCmd::Clear => b("ev3_screen_clear"),
                ScreenCmd::Update => b("ev3_screen_update"),
                ScreenCmd::Text { value, x, y, font, invert } => {
                    let blk = b("ev3_screen_text").field("FONT", font.to_string()).field("COLOR", colour(*invert));
                    let blk = self.inp(blk, "X", x);
                    let blk = self.inp(blk, "Y", y);
                    self.inp(blk, "VALUE", value)
                }
                ScreenCmd::Line { x1, y1, x2, y2, invert } => {
                    let blk = b("ev3_screen_line").field("COLOR", colour(*invert));
                    let blk = self.inp(blk, "X1", x1);
                    let blk = self.inp(blk, "Y1", y1);
                    let blk = self.inp(blk, "X2", x2);
                    self.inp(blk, "Y2", y2)
                }
                ScreenCmd::Rect { x, y, w, h, style } => {
                    let blk = b("ev3_screen_rect").field("FILL", fill(style.fill)).field("COLOR", colour(style.invert));
                    let blk = self.inp(blk, "X", x);
                    let blk = self.inp(blk, "Y", y);
                    let blk = self.inp(blk, "W", w);
                    self.inp(blk, "H", h)
                }
                ScreenCmd::Circle { x, y, r, style } => {
                    let blk = b("ev3_screen_circle").field("FILL", fill(style.fill)).field("COLOR", colour(style.invert));
                    let blk = self.inp(blk, "X", x);
                    let blk = self.inp(blk, "Y", y);
                    self.inp(blk, "R", r)
                }
                ScreenCmd::Image { name, x, y, invert } => {
                    let blk = b("ev3_screen_image").field("NAME", name.as_str()).field("COLOR", colour(*invert));
                    let blk = self.inp(blk, "X", x);
                    self.inp(blk, "Y", y)
                }
                ScreenCmd::Pixel { x, y, invert } => {
                    let blk = b("ev3_screen_pixel").field("COLOR", colour(*invert));
                    let blk = self.inp(blk, "X", x);
                    self.inp(blk, "Y", y)
                }
            },
            StmtKind::Sound(SoundCmd::Tone { freq, seconds, volume, wait }) => {
                let blk = b("ev3_sound_tone").field("WAIT", if *wait { "WAIT" } else { "NOWAIT" });
                let blk = self.inp(blk, "FREQ", freq);
                let blk = self.inp(blk, "SECONDS", seconds);
                self.inp(blk, "VOLUME", volume)
            }
            StmtKind::Sound(SoundCmd::Stop) => b("ev3_sound_stop"),
            StmtKind::Light { color, pulse } => {
                let c = match color {
                    Some(LightColor::Green) => "GREEN",
                    Some(LightColor::Orange) => "ORANGE",
                    Some(LightColor::Red) => "RED",
                    None => "OFF",
                };
                b("ev3_light").field("COLOR", c).field("MODE", if *pulse { "PULSE" } else { "STEADY" })
            }
            StmtKind::TimerReset { timer } => b("ev3_timer_reset").field("TIMER", timer.to_string()),
            StmtKind::GyroReset { port } => b("ev3_gyro_reset").field("PORT", port.to_string()),
            StmtKind::Call { name, args } => {
                let def = self.p.function(name);
                let params: Vec<Param> = (0..args.len())
                    .map(|i| {
                        def.and_then(|f| f.params.get(i).cloned())
                            .unwrap_or(Param { name: format!("{}", i + 1), ty: Type::Number })
                    })
                    .collect();
                let extra = json!({
                    "name": name,
                    "params": params.iter().map(|p| json!({"name": p.name, "type": type_name(p.ty)})).collect::<Vec<_>>(),
                });
                let mut blk = b("ev3_call").extra(extra);
                for (i, (a, p)) in args.iter().zip(&params).enumerate() {
                    let v = self.input(a, param_default(p.ty));
                    blk = blk.input(&format!("ARG{i}"), v);
                }
                blk
            }
            StmtKind::Stop => b("ev3_stop"),
            StmtKind::Unsupported { target, xml } => {
                b("ev3_unsupported").extra(json!({"target": target, "xml": xml}))
            }
        };
        blk.done()
    }

    fn is_text(&self, e: &Expr) -> bool {
        infer(e, &self.scope) == Some(Type::Text)
    }

    pub fn expr(&mut self, e: &Expr) -> Value {
        let id = bid(e.id);
        self.map(e.id, &id);
        let b = |ty: &str| Blk::new(ty, &id);
        let blk = match &e.kind {
            ExprKind::Number(v) => b("ev3_number").field("NUM", num_json(*v)),
            ExprKind::Text(t) => b("ev3_text").field("TEXT", t.as_str()),
            ExprKind::Bool(v) => b("ev3_bool").field("BOOL", boolv(*v)),
            ExprKind::Var(n) => b("ev3_var").field("VAR", n.as_str()),
            ExprKind::Index { var, index } => {
                let blk = b("ev3_list_item").field("VAR", var.as_str());
                self.inp(blk, "INDEX", index)
            }
            ExprKind::Length { var } => b("ev3_list_length").field("VAR", var.as_str()),
            ExprKind::Unary { op, arg } => {
                let ty = if *op == UnOp::Neg { "ev3_negate" } else { "ev3_not" };
                self.inp(b(ty), "X", arg)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let blk = match op {
                    BinOp::Add if self.is_text(e) => b("ev3_join"),
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
                        let o = match op {
                            BinOp::Add => "ADD",
                            BinOp::Sub => "SUB",
                            BinOp::Mul => "MUL",
                            BinOp::Div => "DIV",
                            BinOp::Mod => "MOD",
                            _ => "POW",
                        };
                        b("ev3_arith").field("OP", o)
                    }
                    BinOp::And => b("ev3_logic").field("OP", "AND"),
                    BinOp::Or => b("ev3_logic").field("OP", "OR"),
                    _ => {
                        let o = match op {
                            BinOp::Lt => "LT",
                            BinOp::Le => "LE",
                            BinOp::Gt => "GT",
                            BinOp::Ge => "GE",
                            BinOp::Eq => "EQ",
                            _ => "NE",
                        };
                        b("ev3_compare").field("OP", o)
                    }
                };
                let blk = self.inp(blk, "A", lhs);
                self.inp(blk, "B", rhs)
            }
            ExprKind::Func { func, args } => {
                let (blk, names): (Blk, &[&str]) = match func {
                    MathFunc::Min | MathFunc::Max => (b("ev3_minmax").field("FUNC", func.name()), &["A", "B"]),
                    MathFunc::Random => (b("ev3_random"), &["LO", "HI"]),
                    _ => (b("ev3_math").field("FUNC", func.name()), &["X"]),
                };
                let mut blk = blk;
                for (a, n) in args.iter().zip(names.iter()) {
                    blk = self.inp(blk, n, a);
                }
                blk
            }
            ExprKind::Sensor(r) => match r {
                SensorRead::Touch(p) => b("ev3_touch").field("PORT", p.to_string()),
                SensorRead::Color(p, m) => b("ev3_color").field("PORT", p.to_string()).field(
                    "MODE",
                    match m {
                        ColorMode::Color => "COLOR",
                        ColorMode::Reflected => "REFLECTED",
                        ColorMode::Ambient => "AMBIENT",
                    },
                ),
                SensorRead::Ultrasonic(p, m) => b("ev3_ultrasonic")
                    .field("PORT", p.to_string())
                    .field("MODE", if *m == UltrasonicMode::Cm { "CM" } else { "INCHES" }),
                SensorRead::Gyro(p, m) => b("ev3_gyro")
                    .field("PORT", p.to_string())
                    .field("MODE", if *m == GyroMode::Angle { "ANGLE" } else { "RATE" }),
                SensorRead::InfraredProximity(p) => b("ev3_infrared").field("PORT", p.to_string()),
                SensorRead::Button(btn) => b("ev3_button").field("BUTTON", btn.name()),
                SensorRead::ButtonId => b("ev3_button_id"),
                SensorRead::Timer(t) => b("ev3_timer").field("TIMER", t.to_string()),
                SensorRead::Motor(p, m) => b("ev3_motor_read").field("PORT", port(*p)).field(
                    "MODE",
                    match m {
                        MotorReading::Degrees => "DEGREES",
                        MotorReading::Rotations => "ROTATIONS",
                        MotorReading::Speed => "SPEED",
                    },
                ),
            },
        };
        blk.done()
    }

    fn image_decl(&mut self, v: &ImageDecl) -> Value {
        let id = bid(v.id);
        self.map(v.id, &id);
        Blk::new("ev3_decl_image", &id).field("NAME", v.name.as_str()).field("VALUE", v.literal()).comments(&v.comments).done()
    }

    fn decl(&mut self, v: &VarDecl) -> Value {
        let id = bid(v.id);
        self.map(v.id, &id);
        let blk = match &v.init {
            Literal::Number(x) => Blk::new("ev3_decl_number", &id).field("VALUE", num_json(*x)),
            Literal::Text(t) => Blk::new("ev3_decl_text", &id).field("VALUE", t.as_str()),
            Literal::Bool(x) => Blk::new("ev3_decl_bool", &id).field("VALUE", boolv(*x)),
            Literal::NumberArray(xs) => Blk::new("ev3_decl_list", &id).field("VALUE", list_text(xs)),
        };
        blk.field("NAME", v.name.as_str()).comments(&v.comments).done()
    }
}

pub(crate) fn param_default(t: Type) -> Dflt {
    match t {
        Type::Text => Dflt::Text(""),
        Type::Bool => Dflt::None,
        _ => Dflt::Num(0.0),
    }
}

/// True when every node has a distinct non-zero id (so `b<id>` ids are unique).
fn ids_unique(p: &Program) -> bool {
    struct Ids(HashSet<u32>, bool);
    impl visit::VisitorMut for Ids {
        fn stmt(&mut self, s: &mut Stmt) {
            self.add(s.id)
        }
        fn expr(&mut self, e: &mut Expr) {
            self.add(e.id)
        }
        fn var(&mut self, d: &mut VarDecl) {
            self.add(d.id)
        }
        fn function(&mut self, f: &mut Function) {
            self.add(f.id)
        }
        fn thread(&mut self, t: &mut Thread) {
            self.add(t.id)
        }
    }
    impl Ids {
        fn add(&mut self, id: BlockId) {
            if id.0 == 0 || !self.0.insert(id.0) {
                self.1 = false;
            }
        }
    }
    let mut q = p.clone();
    let mut ids = Ids(HashSet::new(), true);
    visit::visit_program_mut(&mut q, &mut ids);
    ids.1
}

/// IR -> blocks, plus the IR id -> Blockly id map of the produced workspace.
pub fn program_to_blocks_mapped(p: &Program, layout: Option<&Layout>) -> (BlocksDoc, Vec<(u32, String)>) {
    let renumbered;
    let p = if ids_unique(p) {
        p
    } else {
        let mut q = p.clone();
        q.renumber();
        renumbered = q;
        &renumbered
    };
    let mut cx = ToBlocks::new(p);
    // (layout key, block)
    let mut stacks: Vec<(String, Value)> = vec![];
    if !p.vars.is_empty() || !p.images.is_empty() {
        let mut decls: Vec<Value> = p.vars.iter().map(|v| cx.decl(v)).collect();
        decls.extend(p.images.iter().map(|v| cx.image_decl(v)));
        let hat = Blk::new("ev3_vars", "vars").body_next(link(decls)).done();
        stacks.push(("vars".into(), hat));
    }
    match p.threads.first() {
        Some(t) => {
            let id = bid(t.id);
            cx.map(t.id, &id);
            let c = cx.chain(&t.body);
            stacks.push(("main".into(), Blk::new("ev3_main", &id).comments(&t.comments).body_next(c).done()));
        }
        None => stacks.push(("main".into(), Blk::new("ev3_main", "main").done())),
    }
    for (i, t) in p.threads.iter().enumerate().skip(1) {
        let id = bid(t.id);
        cx.map(t.id, &id);
        let c = cx.chain(&t.body);
        stacks.push((format!("thread:{i}"), Blk::new("ev3_thread", &id).comments(&t.comments).body_next(c).done()));
    }
    for f in &p.functions {
        let id = bid(f.id);
        cx.map(f.id, &id);
        cx.scope = Scope::with_params(p, f);
        let c = cx.chain(&f.body);
        cx.scope = Scope::new(p);
        let hat = Blk::new("ev3_def", &id)
            .field("NAME", f.name.as_str())
            .field("PARAMS", params_text(&f.params))
            .comments(&f.comments)
            .body_next(c)
            .done();
        stacks.push((format!("def:{}", f.name), hat));
    }
    let positions = crate::layout::place(&stacks, layout);
    let blocks: Vec<Value> = stacks
        .into_iter()
        .zip(positions)
        .map(|((key, mut b), pos)| {
            b["x"] = num_json(pos.x.round());
            b["y"] = num_json(pos.y.round());
            if layout.is_some_and(|l| l.collapsed.contains(&key)) {
                b["collapsed"] = Value::Bool(true);
            }
            b
        })
        .collect();
    let doc = BlocksDoc {
        name: p.name.clone(),
        trailing_comments: p.trailing_comments.clone(),
        workspace: json!({"blocks": {"languageVersion": 0, "blocks": blocks}}),
    };
    (doc, cx.ids)
}

impl Blk {
    fn body_next(mut self, chain: Option<Value>) -> Self {
        if let Some(c) = chain {
            self.0.insert("next".into(), json!({ "block": c }));
        }
        self
    }
}
