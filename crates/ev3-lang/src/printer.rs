//! Canonical text form of a program (used by `ev3s fmt` and by the block editor's text view).
//!
//! Order: variables, user blocks (`def`), extra threads (`thread:`), main statements.
//! Indentation is 4 spaces; default named arguments are omitted.

use ev3_ir::*;
use std::fmt::Write;

pub fn print_program(p: &Program) -> String {
    let mut out = String::new();
    let mut section = false;
    let gap = |out: &mut String, section: &mut bool| {
        if *section {
            out.push('\n');
        }
        *section = true;
    };
    if !p.vars.is_empty() {
        gap(&mut out, &mut section);
        for v in &p.vars {
            for c in &v.comments {
                let _ = writeln!(out, "{}", comment(c));
            }
            let _ = writeln!(out, "var {} = {}", v.name, literal(&v.init));
        }
    }
    if !p.images.is_empty() {
        gap(&mut out, &mut section);
        for im in &p.images {
            for c in &im.comments {
                let _ = writeln!(out, "{}", comment(c));
            }
            let _ = writeln!(out, "image {} = \"{}\"", im.name, im.literal());
        }
    }
    for f in &p.functions {
        gap(&mut out, &mut section);
        for c in &f.comments {
            let _ = writeln!(out, "{}", comment(c));
        }
        let params: Vec<String> = f
            .params
            .iter()
            .map(|pp| if pp.ty == Type::Number { pp.name.clone() } else { format!("{}: {}", pp.name, pp.ty.keyword()) })
            .collect();
        let _ = writeln!(out, "def {}({}):", f.name, params.join(", "));
        body(&mut out, &f.body, 1);
    }
    for t in p.threads.iter().skip(1) {
        gap(&mut out, &mut section);
        for c in &t.comments {
            let _ = writeln!(out, "{}", comment(c));
        }
        out.push_str("thread:\n");
        body(&mut out, &t.body, 1);
    }
    if let Some(main) = p.threads.first() {
        if !main.body.is_empty() || !main.comments.is_empty() {
            gap(&mut out, &mut section);
            for c in &main.comments {
                let _ = writeln!(out, "{}", comment(c));
            }
            for s in &main.body {
                stmt(&mut out, s, 0);
            }
        }
    }
    if !p.trailing_comments.is_empty() {
        gap(&mut out, &mut section);
        for c in &p.trailing_comments {
            let _ = writeln!(out, "{}", comment(c));
        }
    }
    out
}

fn comment(c: &str) -> String {
    if c.is_empty() {
        "#".into()
    } else {
        format!("# {c}")
    }
}

fn indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("    ");
    }
}

fn body(out: &mut String, b: &[Stmt], level: usize) {
    for s in b {
        stmt(out, s, level);
    }
    if b.iter().all(|s| matches!(s.kind, StmtKind::Comment(_))) {
        indent(out, level);
        out.push_str("pass\n");
    }
}

pub fn number(v: f64) -> String {
    if v == 0.0 {
        return "0".into(); // also -0
    }
    let s = format!("{v}");
    if s.contains('e') || s.contains("inf") || s.contains("NaN") {
        format!("{v:?}")
    } else {
        s
    }
}

fn text_lit(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn bool_lit(b: bool) -> &'static str {
    if b {
        "True"
    } else {
        "False"
    }
}

pub fn literal(l: &Literal) -> String {
    match l {
        Literal::Number(v) => number(*v),
        Literal::Bool(b) => bool_lit(*b).into(),
        Literal::Text(s) => text_lit(s),
        Literal::NumberArray(v) => format!("[{}]", v.iter().map(|x| number(*x)).collect::<Vec<_>>().join(", ")),
    }
}

fn unit_method(u: Unit) -> &'static str {
    match u {
        Unit::Degrees => "on_for_degrees",
        Unit::Rotations => "on_for_rotations",
        Unit::Seconds => "on_for_seconds",
    }
}

fn opts(parts: &mut Vec<String>, name: &str, v: bool, default: bool) {
    if v != default {
        parts.push(format!("{name}={}", bool_lit(v)));
    }
}

fn stmt(out: &mut String, s: &Stmt, level: usize) {
    indent(out, level);
    match &s.kind {
        StmtKind::Comment(c) => {
            out.push_str(&comment(c));
            out.push('\n');
        }
        StmtKind::Set { var, value } => {
            let _ = writeln!(out, "{var} = {}", expr(value));
        }
        StmtKind::SetIndex { var, index, value } => {
            let _ = writeln!(out, "{var}[{}] = {}", expr(index), expr(value));
        }
        StmtKind::Append { var, value } => {
            let _ = writeln!(out, "{var}.append({})", expr(value));
        }
        StmtKind::If { cond, then_body, else_body } => {
            let _ = writeln!(out, "if {}:", expr(cond));
            body(out, then_body, level + 1);
            let mut eb = else_body;
            loop {
                if eb.is_empty() {
                    break;
                }
                if let [Stmt { kind: StmtKind::If { cond, then_body, else_body }, .. }] = eb.as_slice() {
                    indent(out, level);
                    let _ = writeln!(out, "elif {}:", expr(cond));
                    body(out, then_body, level + 1);
                    eb = else_body;
                } else {
                    indent(out, level);
                    out.push_str("else:\n");
                    body(out, eb, level + 1);
                    break;
                }
            }
        }
        StmtKind::Repeat { count, body: b } => {
            let _ = writeln!(out, "repeat {}:", expr(count));
            body(out, b, level + 1);
        }
        StmtKind::Forever { body: b } => {
            out.push_str("forever:\n");
            body(out, b, level + 1);
        }
        StmtKind::While { cond, body: b } => {
            let _ = writeln!(out, "while {}:", expr(cond));
            body(out, b, level + 1);
        }
        StmtKind::RepeatUntil { cond, body: b } => {
            let _ = writeln!(out, "repeat until {}:", expr(cond));
            body(out, b, level + 1);
        }
        StmtKind::Break => out.push_str("break\n"),
        StmtKind::Stop => out.push_str("stop\n"),
        StmtKind::Wait(Wait::Seconds(e)) => {
            let _ = writeln!(out, "wait {}", expr(e));
        }
        StmtKind::Wait(Wait::Until(e)) => {
            let _ = writeln!(out, "wait until {}", expr(e));
        }
        StmtKind::Motor(m) => {
            let obj = match m.kind {
                MotorKind::Large => "motor",
                MotorKind::Medium => "medium",
            };
            let call = match &m.action {
                MotorAction::On { power } => format!("on({})", expr(power)),
                MotorAction::Raw { power } => format!("raw({})", expr(power)),
                MotorAction::OnFor { power, amount, unit, brake } => {
                    let mut parts = vec![expr(power), expr(amount)];
                    opts(&mut parts, "brake", *brake, true);
                    format!("{}({})", unit_method(*unit), parts.join(", "))
                }
                MotorAction::Off { brake: true } => "off()".into(),
                MotorAction::Off { brake: false } => "coast()".into(),
                MotorAction::ResetRotation => "reset()".into(),
            };
            let _ = writeln!(out, "{obj}.{}.{call}", m.port.letter());
        }
        StmtKind::Move(m) => {
            let obj = match m.style {
                MoveStyle::Tank => "tank",
                MoveStyle::Steer => "steer",
            };
            let call = match &m.action {
                MoveAction::On { a, b } => format!("on({}, {})", expr(a), expr(b)),
                MoveAction::OnFor { a, b, amount, unit, brake } => {
                    let mut parts = vec![expr(a), expr(b), expr(amount)];
                    opts(&mut parts, "brake", *brake, true);
                    format!("{}({})", unit_method(*unit), parts.join(", "))
                }
                MoveAction::Off { brake: true } => "off()".into(),
                MoveAction::Off { brake: false } => "coast()".into(),
            };
            let _ = writeln!(out, "{obj}.{}{}.{call}", m.left.letter(), m.right.letter());
        }
        StmtKind::Screen(c) => {
            let call = match c {
                ScreenCmd::Clear => "clear()".to_string(),
                ScreenCmd::Update => "update()".to_string(),
                ScreenCmd::Text { value, x, y, font, invert } => {
                    let mut parts = vec![expr(value), expr(x), expr(y)];
                    if *font != 0 {
                        parts.push(format!("font={font}"));
                    }
                    opts(&mut parts, "invert", *invert, false);
                    format!("text({})", parts.join(", "))
                }
                ScreenCmd::Line { x1, y1, x2, y2, invert } => {
                    let mut parts = vec![expr(x1), expr(y1), expr(x2), expr(y2)];
                    opts(&mut parts, "invert", *invert, false);
                    format!("line({})", parts.join(", "))
                }
                ScreenCmd::Rect { x, y, w, h, style } => {
                    let mut parts = vec![expr(x), expr(y), expr(w), expr(h)];
                    opts(&mut parts, "fill", style.fill, false);
                    opts(&mut parts, "invert", style.invert, false);
                    format!("rect({})", parts.join(", "))
                }
                ScreenCmd::Circle { x, y, r, style } => {
                    let mut parts = vec![expr(x), expr(y), expr(r)];
                    opts(&mut parts, "fill", style.fill, false);
                    opts(&mut parts, "invert", style.invert, false);
                    format!("circle({})", parts.join(", "))
                }
                ScreenCmd::Image { name, x, y, invert } => {
                    let mut parts = vec![name.clone(), expr(x), expr(y)];
                    opts(&mut parts, "invert", *invert, false);
                    format!("image({})", parts.join(", "))
                }
                ScreenCmd::Pixel { x, y, invert } => {
                    let mut parts = vec![expr(x), expr(y)];
                    opts(&mut parts, "invert", *invert, false);
                    format!("pixel({})", parts.join(", "))
                }
            };
            let _ = writeln!(out, "screen.{call}");
        }
        StmtKind::Sound(SoundCmd::Tone { freq, seconds, volume, wait }) => {
            let mut parts = vec![expr(freq), expr(seconds)];
            if volume.as_number() != Some(100.0) || !matches!(volume.kind, ExprKind::Number(_)) {
                parts.push(format!("volume={}", expr(volume)));
            }
            opts(&mut parts, "wait", *wait, true);
            let _ = writeln!(out, "sound.tone({})", parts.join(", "));
        }
        StmtKind::Sound(SoundCmd::Stop) => out.push_str("sound.stop()\n"),
        StmtKind::Light { color, pulse } => {
            let name = match color {
                None => "off",
                Some(LightColor::Green) => "green",
                Some(LightColor::Orange) => "orange",
                Some(LightColor::Red) => "red",
            };
            let p = if *pulse && color.is_some() { "pulse=True" } else { "" };
            let _ = writeln!(out, "light.{name}({p})");
        }
        StmtKind::TimerReset { timer } => {
            let _ = writeln!(out, "timer({timer}).reset()");
        }
        StmtKind::GyroReset { port } => {
            let _ = writeln!(out, "gyro({port}).reset()");
        }
        StmtKind::Call { name, args } => {
            let _ = writeln!(out, "{name}({})", args.iter().map(expr).collect::<Vec<_>>().join(", "));
        }
        StmtKind::Unsupported { target, .. } => {
            // Not representable as text: keep a marker comment so the user sees it.
            let _ = writeln!(out, "# [EV3-G block not supported: {target}]");
        }
    }
}

fn prec(e: &Expr) -> u8 {
    match &e.kind {
        ExprKind::Binary { op, .. } => op.precedence(),
        ExprKind::Unary { op: UnOp::Not, .. } => 3,
        ExprKind::Unary { op: UnOp::Neg, .. } => 7,
        ExprKind::Number(v) if *v < 0.0 => 7,
        _ => 10,
    }
}

fn paren_if(e: &Expr, cond: bool) -> String {
    if cond {
        format!("({})", expr(e))
    } else {
        expr(e)
    }
}

pub fn expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Number(v) => number(*v),
        ExprKind::Bool(b) => bool_lit(*b).into(),
        ExprKind::Text(s) => text_lit(s),
        ExprKind::Var(v) => v.clone(),
        ExprKind::Index { var, index } => format!("{var}[{}]", expr(index)),
        ExprKind::Length { var } => format!("len({var})"),
        ExprKind::Unary { op: UnOp::Not, arg } => format!("not {}", paren_if(arg, prec(arg) < 3)),
        ExprKind::Unary { op: UnOp::Neg, arg } => {
            // `-(3)` keeps a negation of a literal distinct from the literal -3
            let lit = matches!(arg.kind, ExprKind::Number(_));
            format!("-{}", paren_if(arg, lit || prec(arg) < 8))
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let p = op.precedence();
            let (lp, rp) = if *op == BinOp::Pow {
                (prec(lhs) <= p, prec(rhs) < 7)
            } else if op.is_comparison() {
                (prec(lhs) <= p, prec(rhs) <= p)
            } else {
                (prec(lhs) < p, prec(rhs) <= p)
            };
            format!("{} {} {}", paren_if(lhs, lp), op.symbol(), paren_if(rhs, rp))
        }
        ExprKind::Func { func, args } => format!("{}({})", func.name(), args.iter().map(expr).collect::<Vec<_>>().join(", ")),
        ExprKind::Sensor(s) => sensor(s),
    }
}

fn sensor(s: &SensorRead) -> String {
    match s {
        SensorRead::Touch(p) => format!("touch({p}).pressed"),
        SensorRead::Color(p, m) => format!(
            "color({p}).{}",
            match m {
                ColorMode::Color => "color",
                ColorMode::Reflected => "reflected",
                ColorMode::Ambient => "ambient",
            }
        ),
        SensorRead::Ultrasonic(p, m) => format!(
            "ultrasonic({p}).{}",
            match m {
                UltrasonicMode::Cm => "cm",
                UltrasonicMode::Inches => "inches",
            }
        ),
        SensorRead::Gyro(p, m) => format!(
            "gyro({p}).{}",
            match m {
                GyroMode::Angle => "angle",
                GyroMode::Rate => "rate",
            }
        ),
        SensorRead::InfraredProximity(p) => format!("infrared({p}).proximity"),
        SensorRead::Button(b) => format!("button.{}", b.name()),
        SensorRead::ButtonId => "button.id".into(),
        SensorRead::Timer(t) => format!("timer({t})"),
        SensorRead::Motor(p, r) => format!(
            "motor.{}.{}",
            p.letter(),
            match r {
                MotorReading::Degrees => "degrees",
                MotorReading::Rotations => "rotations",
                MotorReading::Speed => "speed",
            }
        ),
    }
}
