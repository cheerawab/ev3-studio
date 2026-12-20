//! Static checks: names, types, ranges, loops, recursion.

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::visit::{walk_expr, walk_stmts};
use std::collections::{HashMap, HashSet};

/// Words that cannot be used as variable / block names.
pub const RESERVED: &[&str] = &[
    "var", "def", "thread", "if", "elif", "else", "repeat", "until", "forever", "while", "break", "wait", "stop",
    "and", "or", "not", "True", "False", "true", "false", "len", "motor", "medium", "tank", "steer", "screen",
    "sound", "light", "touch", "color", "ultrasonic", "gyro", "infrared", "button", "timer", "number", "bool",
    "text", "pass",
];

/// Longest text the brick program can hold (64-byte buffers incl. the terminating 0).
pub const MAX_TEXT_BYTES: usize = 63;

/// Lookup scope for type inference: globals plus the parameters of the current block.
pub struct Scope<'a> {
    pub globals: HashMap<&'a str, Type>,
    pub params: HashMap<&'a str, Type>,
}

impl<'a> Scope<'a> {
    pub fn new(p: &'a Program) -> Self {
        Scope { globals: p.vars.iter().map(|v| (v.name.as_str(), v.ty())).collect(), params: HashMap::new() }
    }
    pub fn with_params(p: &'a Program, f: &'a Function) -> Self {
        let mut s = Scope::new(p);
        s.params = f.params.iter().map(|pp| (pp.name.as_str(), pp.ty)).collect();
        s
    }
    pub fn lookup(&self, name: &str) -> Option<Type> {
        self.params.get(name).or_else(|| self.globals.get(name)).copied()
    }
}

fn type_key(t: Type) -> &'static str {
    match t {
        Type::Number => "type.number",
        Type::Bool => "type.bool",
        Type::Text => "type.text",
        Type::NumberArray => "type.array",
    }
}

/// Type of an expression (None if it contains an error).
pub fn infer(e: &Expr, scope: &Scope) -> Option<Type> {
    let mut d = vec![];
    infer_inner(e, scope, &mut d)
}

fn mismatch(span: Span, what: &str, expected: Type, found: Type) -> Diagnostic {
    Diagnostic::error("check.type_mismatch", span)
        .arg("what", what)
        .arg("expected", type_key(expected))
        .arg("found", type_key(found))
}

fn infer_inner(e: &Expr, scope: &Scope, d: &mut Vec<Diagnostic>) -> Option<Type> {
    match &e.kind {
        ExprKind::Number(_) => Some(Type::Number),
        ExprKind::Bool(_) => Some(Type::Bool),
        ExprKind::Text(t) => {
            if t.len() > MAX_TEXT_BYTES {
                d.push(Diagnostic::error("check.text_too_long", e.span).arg("max", MAX_TEXT_BYTES));
            }
            Some(Type::Text)
        }
        ExprKind::Var(n) => match scope.lookup(n) {
            Some(t) => Some(t),
            None => {
                d.push(Diagnostic::error("check.undefined_var", e.span).arg("name", n));
                None
            }
        },
        ExprKind::Index { var, index } => {
            expect(index, Type::Number, "what.index", scope, d);
            match scope.lookup(var) {
                Some(Type::NumberArray) => Some(Type::Number),
                Some(_) => {
                    d.push(Diagnostic::error("check.not_array", e.span).arg("name", var));
                    None
                }
                None => {
                    d.push(Diagnostic::error("check.undefined_var", e.span).arg("name", var));
                    None
                }
            }
        }
        ExprKind::Length { var } => match scope.lookup(var) {
            Some(Type::NumberArray) => Some(Type::Number),
            Some(_) => {
                d.push(Diagnostic::error("check.not_array", e.span).arg("name", var));
                None
            }
            None => {
                d.push(Diagnostic::error("check.undefined_var", e.span).arg("name", var));
                None
            }
        },
        ExprKind::Unary { op, arg } => match op {
            UnOp::Neg => {
                expect(arg, Type::Number, "what.operand", scope, d);
                Some(Type::Number)
            }
            UnOp::Not => {
                expect(arg, Type::Bool, "what.operand", scope, d);
                Some(Type::Bool)
            }
        },
        ExprKind::Binary { op, lhs, rhs } => {
            let lt = infer_inner(lhs, scope, d);
            let rt = infer_inner(rhs, scope, d);
            let (lt, rt) = (lt?, rt?);
            match op {
                BinOp::Add if lt == Type::Text || rt == Type::Text => {
                    for (t, x) in [(lt, lhs), (rt, rhs)] {
                        if t != Type::Text && t != Type::Number {
                            d.push(mismatch(x.span, "what.operand", Type::Text, t));
                        }
                    }
                    Some(Type::Text)
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
                    for (t, x) in [(lt, lhs), (rt, rhs)] {
                        if t == Type::Text {
                            d.push(Diagnostic::error("check.text_op", x.span));
                        } else if t != Type::Number {
                            d.push(mismatch(x.span, "what.operand", Type::Number, t));
                        }
                    }
                    Some(Type::Number)
                }
                BinOp::Eq | BinOp::Ne => {
                    if lt != rt || lt == Type::NumberArray {
                        d.push(mismatch(rhs.span, "what.operand", lt, rt));
                    }
                    Some(Type::Bool)
                }
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    for (t, x) in [(lt, lhs), (rt, rhs)] {
                        if t == Type::Text {
                            d.push(Diagnostic::error("check.text_op", x.span));
                        } else if t != Type::Number {
                            d.push(mismatch(x.span, "what.operand", Type::Number, t));
                        }
                    }
                    Some(Type::Bool)
                }
                BinOp::And | BinOp::Or => {
                    for (t, x) in [(lt, lhs), (rt, rhs)] {
                        if t != Type::Bool {
                            d.push(mismatch(x.span, "what.operand", Type::Bool, t));
                        }
                    }
                    Some(Type::Bool)
                }
            }
        }
        ExprKind::Func { func, args } => {
            if args.len() != func.arity() {
                d.push(
                    Diagnostic::error("parse.arg_count", e.span)
                        .arg("name", func.name())
                        .arg("expected", func.arity())
                        .arg("found", args.len()),
                );
            }
            for a in args {
                expect(a, Type::Number, "what.argument", scope, d);
            }
            Some(Type::Number)
        }
        ExprKind::Sensor(s) => {
            check_sensor(s, e.span, d);
            Some(s.ty())
        }
    }
}

fn check_range(v: i64, min: i64, max: i64, what: &str, span: Span, d: &mut Vec<Diagnostic>) {
    if v < min || v > max {
        d.push(Diagnostic::error("check.range", span).arg("what", what).arg("min", min).arg("max", max));
    }
}

fn check_sensor(s: &SensorRead, span: Span, d: &mut Vec<Diagnostic>) {
    match s {
        SensorRead::Touch(p)
        | SensorRead::Color(p, _)
        | SensorRead::Ultrasonic(p, _)
        | SensorRead::Gyro(p, _)
        | SensorRead::InfraredProximity(p) => check_range(*p as i64, 1, 4, "what.port", span, d),
        SensorRead::Timer(t) => check_range(*t as i64, 1, 8, "what.timer", span, d),
        _ => {}
    }
}

fn expect(e: &Expr, t: Type, what: &str, scope: &Scope, d: &mut Vec<Diagnostic>) {
    if let Some(found) = infer_inner(e, scope, d) {
        if found != t {
            d.push(mismatch(e.span, what, t, found));
        }
    }
}

/// Runs all checks. Returns errors and warnings (empty = OK).
pub fn check(p: &Program) -> Vec<Diagnostic> {
    let mut d = vec![];
    let mut seen = HashSet::new();
    for v in &p.vars {
        if RESERVED.contains(&v.name.as_str()) {
            d.push(Diagnostic::error("check.reserved", v.span).arg("name", &v.name));
        }
        if !seen.insert(v.name.as_str()) {
            d.push(Diagnostic::error("check.duplicate_var", v.span).arg("name", &v.name));
        }
        if let Literal::Text(t) = &v.init {
            if t.len() > MAX_TEXT_BYTES {
                d.push(Diagnostic::error("check.text_too_long", v.span).arg("max", MAX_TEXT_BYTES));
            }
        }
    }
    let mut iseen = HashSet::new();
    for im in &p.images {
        if RESERVED.contains(&im.name.as_str()) {
            d.push(Diagnostic::error("check.reserved", im.span).arg("name", &im.name));
        }
        if !iseen.insert(im.name.as_str()) {
            d.push(Diagnostic::error("check.duplicate_image", im.span).arg("name", &im.name));
        }
        if im.width == 0 || im.height == 0 || im.width > MAX_IMAGE_W || im.height > MAX_IMAGE_H || im.pixels().is_none() {
            d.push(Diagnostic::error("check.bad_image", im.span).arg("name", &im.name));
        }
    }
    let mut fseen = HashSet::new();
    for f in &p.functions {
        if RESERVED.contains(&f.name.as_str()) {
            d.push(Diagnostic::error("check.reserved", f.span).arg("name", &f.name));
        }
        if !fseen.insert(f.name.as_str()) {
            d.push(Diagnostic::error("check.duplicate_function", f.span).arg("name", &f.name));
        }
        let mut pseen = HashSet::new();
        for prm in &f.params {
            if !pseen.insert(prm.name.as_str()) {
                d.push(Diagnostic::error("check.duplicate_param", f.span).arg("name", &prm.name));
            }
            if prm.ty == Type::NumberArray {
                d.push(Diagnostic::error("parse.bad_type", f.span).arg("name", "array"));
            }
        }
        let scope = Scope::with_params(p, f);
        check_body(p, &f.body, &scope, 0, &mut d);
    }
    for t in &p.threads {
        let scope = Scope::new(p);
        check_body(p, &t.body, &scope, 0, &mut d);
    }
    check_recursion(p, &mut d);
    check_motor_kinds(p, &mut d);
    check_glyphs(p, &mut d);
    d
}

/// Warns about characters that cannot be drawn: not in the brick fonts (ASCII) and not in the
/// glyph table. They show as a box.
fn check_glyphs(p: &Program, d: &mut Vec<Diagnostic>) {
    let warn = |text: &str, span: Span, d: &mut Vec<Diagnostic>| {
        let missing = crate::text::chars_without_glyph(text);
        if !missing.is_empty() {
            d.push(Diagnostic::warning("check.no_glyph", span).arg("chars", missing));
        }
    };
    for v in &p.vars {
        if let Literal::Text(t) = &v.init {
            warn(t, v.span, d);
        }
    }
    let bodies = p.functions.iter().map(|f| &f.body).chain(p.threads.iter().map(|t| &t.body));
    for b in bodies {
        walk_stmts(b, &mut |s| {
            for e in crate::visit::stmt_exprs(&s.kind) {
                walk_expr(e, &mut |x| {
                    if let ExprKind::Text(t) = &x.kind {
                        warn(t, x.span, d);
                    }
                });
            }
        });
    }
}

fn check_body(p: &Program, body: &[Stmt], scope: &Scope, loop_depth: u32, d: &mut Vec<Diagnostic>) {
    for s in body {
        check_stmt(p, s, scope, loop_depth, d);
    }
}

fn check_stmt(p: &Program, s: &Stmt, scope: &Scope, loop_depth: u32, d: &mut Vec<Diagnostic>) {
    let sp = s.span;
    match &s.kind {
        StmtKind::Comment(_) | StmtKind::Stop => {}
        StmtKind::Set { var, value } => match scope.lookup(var) {
            None => d.push(Diagnostic::error("check.undefined_var", sp).arg("name", var)),
            Some(t) => {
                if let Some(vt) = infer_inner(value, scope, d) {
                    let ok = vt == t || (t == Type::Text && vt == Type::Number);
                    if !ok {
                        d.push(mismatch(value.span, "what.value", t, vt));
                    }
                }
            }
        },
        StmtKind::SetIndex { var, index, value } => {
            match scope.lookup(var) {
                None => d.push(Diagnostic::error("check.undefined_var", sp).arg("name", var)),
                Some(Type::NumberArray) => {}
                Some(_) => d.push(Diagnostic::error("check.not_array", sp).arg("name", var)),
            }
            expect(index, Type::Number, "what.index", scope, d);
            expect(value, Type::Number, "what.value", scope, d);
        }
        StmtKind::Append { var, value } => {
            match scope.lookup(var) {
                None => d.push(Diagnostic::error("check.undefined_var", sp).arg("name", var)),
                Some(Type::NumberArray) => {}
                Some(_) => d.push(Diagnostic::error("check.not_array", sp).arg("name", var)),
            }
            expect(value, Type::Number, "what.value", scope, d);
        }
        StmtKind::If { cond, then_body, else_body } => {
            expect(cond, Type::Bool, "what.condition", scope, d);
            check_body(p, then_body, scope, loop_depth, d);
            check_body(p, else_body, scope, loop_depth, d);
        }
        StmtKind::Repeat { count, body } => {
            expect(count, Type::Number, "what.count", scope, d);
            check_body(p, body, scope, loop_depth + 1, d);
        }
        StmtKind::Forever { body } => check_body(p, body, scope, loop_depth + 1, d),
        StmtKind::While { cond, body } | StmtKind::RepeatUntil { cond, body } => {
            expect(cond, Type::Bool, "what.condition", scope, d);
            check_body(p, body, scope, loop_depth + 1, d);
        }
        StmtKind::Break => {
            if loop_depth == 0 {
                d.push(Diagnostic::error("check.break_outside_loop", sp));
            }
        }
        StmtKind::Wait(Wait::Seconds(e)) => expect(e, Type::Number, "what.value", scope, d),
        StmtKind::Wait(Wait::Until(e)) => expect(e, Type::Bool, "what.condition", scope, d),
        StmtKind::Motor(_) | StmtKind::Move(_) | StmtKind::Sound(_) => {
            for e in crate::visit::stmt_exprs(&s.kind) {
                expect(e, Type::Number, "what.argument", scope, d);
            }
            if let StmtKind::Move(m) = &s.kind {
                if m.left == m.right {
                    d.push(Diagnostic::error("check.same_ports", sp));
                }
            }
        }
        StmtKind::Screen(c) => {
            if let ScreenCmd::Image { name, .. } = c {
                if !p.images.iter().any(|i| &i.name == name) {
                    d.push(Diagnostic::error("check.undefined_image", sp).arg("name", name));
                }
            }
            if let ScreenCmd::Text { value, font, .. } = c {
                let parts = crate::text::text_parts(value, scope);
                if crate::text::has_glyph_chars(&parts) && crate::text::is_laid_out_by_compiler(&parts) {
                    // Drawn piece by piece (see `text`): the pieces never share a text buffer, so
                    // the fixed ones may be longer than MAX_TEXT_BYTES.
                    for part in &parts {
                        if let crate::text::TextPart::Changing(e, _) = part {
                            infer_inner(e, scope, d);
                        }
                    }
                } else if let Some(t) = infer_inner(value, scope, d) {
                    if t != Type::Text && t != Type::Number && t != Type::Bool {
                        d.push(mismatch(value.span, "what.value", Type::Text, t));
                    }
                }
                check_range(*font as i64, 0, 2, "what.font", sp, d);
            }
            for (i, e) in crate::visit::stmt_exprs(&s.kind).into_iter().enumerate() {
                if matches!(c, ScreenCmd::Text { .. }) && i == 0 {
                    continue;
                }
                expect(e, Type::Number, "what.argument", scope, d);
            }
        }
        StmtKind::Light { .. } => {}
        StmtKind::TimerReset { timer } => check_range(*timer as i64, 1, 8, "what.timer", sp, d),
        StmtKind::GyroReset { port } => check_range(*port as i64, 1, 4, "what.port", sp, d),
        StmtKind::Call { name, args } => match p.function(name) {
            None => d.push(Diagnostic::error("check.undefined_function", sp).arg("name", name)),
            Some(f) => {
                if f.params.len() != args.len() {
                    d.push(
                        Diagnostic::error("parse.arg_count", sp)
                            .arg("name", name)
                            .arg("expected", f.params.len())
                            .arg("found", args.len()),
                    );
                }
                for (a, prm) in args.iter().zip(&f.params) {
                    if let Some(t) = infer_inner(a, scope, d) {
                        let ok = t == prm.ty || (prm.ty == Type::Text && t == Type::Number);
                        if !ok {
                            d.push(mismatch(a.span, "what.argument", prm.ty, t));
                        }
                    }
                }
            }
        },
        StmtKind::Unsupported { target, .. } => {
            d.push(Diagnostic::warning("check.unsupported", sp).arg("target", target));
        }
    }
}

/// Names of user blocks called (directly) from a body.
pub fn called_functions(body: &[Stmt]) -> Vec<String> {
    let mut out = vec![];
    walk_stmts(body, &mut |s| {
        if let StmtKind::Call { name, .. } = &s.kind {
            if !out.contains(name) {
                out.push(name.clone());
            }
        }
    });
    out
}

fn check_recursion(p: &Program, d: &mut Vec<Diagnostic>) {
    let graph: HashMap<&str, Vec<String>> =
        p.functions.iter().map(|f| (f.name.as_str(), called_functions(&f.body))).collect();
    for f in &p.functions {
        // DFS from f looking for f
        let mut stack: Vec<String> = graph.get(f.name.as_str()).cloned().unwrap_or_default();
        let mut seen = HashSet::new();
        while let Some(n) = stack.pop() {
            if n == f.name {
                d.push(Diagnostic::error("check.recursion", f.span).arg("name", &f.name));
                break;
            }
            if seen.insert(n.clone()) {
                if let Some(next) = graph.get(n.as_str()) {
                    stack.extend(next.iter().cloned());
                }
            }
        }
    }
}

fn check_motor_kinds(p: &Program, d: &mut Vec<Diagnostic>) {
    let mut kinds: HashMap<MotorPort, (MotorKind, Span)> = HashMap::new();
    let bodies = p.functions.iter().map(|f| &f.body).chain(p.threads.iter().map(|t| &t.body));
    for b in bodies {
        walk_stmts(b, &mut |s| {
            let mut uses = vec![];
            match &s.kind {
                StmtKind::Motor(m) => uses.push((m.port, m.kind)),
                StmtKind::Move(m) => {
                    uses.push((m.left, MotorKind::Large));
                    uses.push((m.right, MotorKind::Large))
                }
                _ => {}
            }
            for (port, kind) in uses {
                match kinds.get(&port) {
                    Some((k, _)) if *k != kind => {
                        d.push(Diagnostic::error("check.motor_kind_conflict", s.span).arg("port", port.letter()))
                    }
                    Some(_) => {}
                    None => {
                        kinds.insert(port, (kind, s.span));
                    }
                }
            }
        });
    }
}

/// Collects every sensor read used by the program (for port setup / EV3-G export).
pub fn sensor_reads(p: &Program) -> Vec<SensorRead> {
    let mut out: Vec<SensorRead> = vec![];
    let bodies = p.functions.iter().map(|f| &f.body).chain(p.threads.iter().map(|t| &t.body));
    for b in bodies {
        walk_stmts(b, &mut |s| {
            for e in crate::visit::stmt_exprs(&s.kind) {
                walk_expr(e, &mut |x| {
                    if let ExprKind::Sensor(r) = &x.kind {
                        if !out.contains(r) {
                            out.push(*r)
                        }
                    }
                });
            }
        });
    }
    out
}
