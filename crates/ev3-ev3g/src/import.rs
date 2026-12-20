//! EV3-G XML → IR.
//!
//! Each chain of blocks (thread, loop body, switch case) is walked along its sequence wires.
//! Data operations (variable reads, math, compare, logic, sensors) become IR expressions that
//! are inlined into the statement consuming them. A value is stored in a temporary variable
//! `_tN` instead when inlining would change the meaning: an impure value (sensor, random)
//! with several consumers, or a value whose variables are written before its last use.

use crate::equation::{self, Eq, EqOp};
use crate::export::written_vars;
use crate::recipes::{unescape, WIRED_TEXT};
use crate::validate::{parse_joints, scope_nodes, wire_ends};
use crate::xmlw::{direct_terminals, strip_bom};
use crate::{Import, ImportError};
use ev3_ir::visit::walk_expr;
use ev3_ir::*;
use std::collections::{BTreeMap, HashMap, HashSet};

type Key = (String, String);
type XNode<'a, 'i> = roxmltree::Node<'a, 'i>;

/// One block diagram: its nodes and wires.
struct XScope<'a, 'i> {
    nodes: HashMap<String, XNode<'a, 'i>>,
    builtin: HashMap<String, String>,
    /// data input (node, terminal) → source (node, terminal)
    feed: HashMap<Key, Key>,
    /// data source → destinations
    dsts: HashMap<Key, Vec<Key>>,
    /// sequence output (node, terminal) → next node
    seq: HashMap<Key, String>,
}

impl<'a, 'i> XScope<'a, 'i> {
    fn new(container: XNode<'a, 'i>) -> Self {
        let s = scope_nodes(container);
        let nodes: HashMap<String, XNode> = s.nodes.iter().cloned().collect();
        let mut builtin = HashMap::new();
        for ch in container
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().ends_with("BuiltInMethod"))
        {
            if let (Some(kind), Some(b)) = (
                ch.attribute("CallType"),
                ch.children().find(|n| n.is_element()),
            ) {
                if let Some(id) = b.attribute("Id") {
                    builtin.insert(kind.to_string(), id.to_string());
                }
            }
        }
        let mut xs = XScope {
            nodes,
            builtin,
            feed: HashMap::new(),
            dsts: HashMap::new(),
            seq: HashMap::new(),
        };
        for (_, w) in &s.wires {
            let Ok(j) = parse_joints(w.attribute("Joints").unwrap_or("")) else {
                continue;
            };
            let ends = wire_ends(&j);
            if ends.len() < 2 {
                continue;
            }
            let src = ends[0].clone();
            let is_seq = xs
                .term(&src.0, &src.1)
                .and_then(|t| t.attribute("DataType"))
                .is_some_and(|d| d.contains("SequenceWire"));
            if is_seq {
                xs.seq.insert(src, ends[1].0.clone());
            } else {
                for d in &ends[1..] {
                    xs.feed.insert(d.clone(), src.clone());
                    xs.dsts.entry(src.clone()).or_default().push(d.clone());
                }
            }
        }
        xs
    }
    fn term(&self, node: &str, term: &str) -> Option<XNode<'a, 'i>> {
        let n = self.nodes.get(node)?;
        direct_terminals(*n)
            .into_iter()
            .find(|t| t.attribute("Id") == Some(term))
    }
    fn next(&self, id: &str) -> Option<String> {
        let el = self.nodes.get(id)?;
        let (node, term) = match el.tag_name().name() {
            "PairedConfigurableMethodCall" => (
                el.attribute("PairedStructure")?.to_string(),
                "SequenceOut".to_string(),
            ),
            "SequenceNode" => {
                let t = direct_terminals(*el)
                    .into_iter()
                    .find(|t| t.attribute("Direction") == Some("Output"))?;
                (id.to_string(), t.attribute("Id")?.to_string())
            }
            _ => (id.to_string(), "SequenceOut".to_string()),
        };
        self.seq.get(&(node, term)).cloned()
    }
    fn chain(&self, start: &str, end: Option<&str>) -> Vec<String> {
        let mut out = vec![];
        let mut seen = HashSet::new();
        let mut cur = self.next(start);
        while let Some(n) = cur {
            if Some(n.as_str()) == end || !seen.insert(n.clone()) || !self.nodes.contains_key(&n) {
                break;
            }
            cur = self.next(&n);
            out.push(n);
        }
        out
    }
}

fn cv<'x>(el: XNode<'x, '_>, term: &str) -> Option<&'x str> {
    direct_terminals(el)
        .into_iter()
        .find(|t| t.attribute("Id") == Some(term))
        .and_then(|t| t.parent())
        .and_then(|p| p.attribute("ConfiguredValue"))
}

fn tgt(el: XNode) -> String {
    unescape(el.attribute("Target").unwrap_or(""))
}

fn parse_num(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_list(s: &str) -> Option<Vec<f64>> {
    let inner = s.trim().strip_prefix('[')?.strip_suffix(']')?;
    if inner.trim().is_empty() {
        return Some(vec![]);
    }
    inner.split(',').map(parse_num).collect()
}

fn sensor_port(s: &str) -> Option<u8> {
    let p: u8 = s.strip_prefix("1.")?.parse().ok()?;
    (1..=4).contains(&p).then_some(p)
}

fn motor_port(s: &str) -> Option<MotorPort> {
    let r = s.strip_prefix("1.")?;
    let mut cs = r.chars();
    let c = cs.next()?;
    if cs.next().is_some() {
        return None;
    }
    MotorPort::from_letter(c)
}

fn move_ports(s: &str) -> Option<(MotorPort, MotorPort)> {
    let (a, b) = s.strip_prefix("1.")?.split_once('+')?;
    let (a, b) = (
        motor_port(&format!("1.{a}"))?,
        motor_port(&format!("1.{b}"))?,
    );
    (a != b).then_some((a, b))
}

fn ex(k: ExprKind) -> Expr {
    Expr::new(k)
}
fn num(v: f64) -> Expr {
    Expr::num(v)
}
fn var(n: &str) -> Expr {
    ex(ExprKind::Var(n.to_string()))
}
fn bin(op: BinOp, l: Expr, r: Expr) -> Expr {
    ex(ExprKind::Binary {
        op,
        lhs: Box::new(l),
        rhs: Box::new(r),
    })
}
fn not(e: Expr) -> Expr {
    ex(ExprKind::Unary {
        op: UnOp::Not,
        arg: Box::new(e),
    })
}
fn func(f: MathFunc, args: Vec<Expr>) -> Expr {
    ex(ExprKind::Func { func: f, args })
}
fn sensor(s: SensorRead) -> Expr {
    ex(ExprKind::Sensor(s))
}
fn st(k: StmtKind) -> Stmt {
    Stmt::new(k)
}

fn is_pure(e: &Expr) -> bool {
    let mut pure = true;
    walk_expr(e, &mut |x| {
        if matches!(
            x.kind,
            ExprKind::Sensor(_)
                | ExprKind::Func {
                    func: MathFunc::Random,
                    ..
                }
        ) {
            pure = false
        }
    });
    pure
}

fn deps(e: &Expr) -> HashSet<String> {
    let mut out = HashSet::new();
    walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Var(v) | ExprKind::Index { var: v, .. } | ExprKind::Length { var: v } => {
            out.insert(v.clone());
        }
        _ => {}
    });
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Want {
    Num,
    Bool,
    Text,
}

#[derive(Clone, Debug)]
enum Arr {
    Var(String),
    Write(String, Expr, Expr),
    Append(String, Expr),
    Lit(Vec<f64>),
}

#[derive(Clone, Debug)]
enum V {
    Num(Expr),
    Bool(Expr),
    Text(Expr),
    Arr(Arr),
    Unknown,
}

struct Slot {
    v: V,
    left: usize,
}

/// State of one chain being imported.
struct St {
    vals: BTreeMap<Key, Slot>,
    members: HashSet<String>,
    out: Vec<Stmt>,
}

impl St {
    fn new(members: impl IntoIterator<Item = String>) -> St {
        St {
            vals: BTreeMap::new(),
            members: members.into_iter().collect(),
            out: vec![],
        }
    }
}

const COMPARES: &[&str] = &[
    "TouchCompare.vix",
    "ButtonCompare.vix",
    "ColorCompare.vix",
    "ColorReflectedIntensityCompare.vix",
    "ColorAmbientIntensityCompare.vix",
    "DistanceCMCompare.vix",
    "DistanceInchesCompare.vix",
    "GyroAngleCompare.vix",
    "GyroRateCompare.vix",
    "IRProximityCompare.vix",
    "TimerCompare.vix",
    "RotationDegreesCompare.vix",
    "RotationRotationsCompare.vix",
    "MotorSpeedCompare.vix",
];

/// Measure blocks: target → (output terminal, sensor constructor from the port value).
fn measure(t: &str, port: &str) -> Option<(&'static str, Option<SensorRead>)> {
    let sp = sensor_port(port);
    let mp = motor_port(port);
    Some(match t {
        "TouchValue.vix" => ("State", sp.map(SensorRead::Touch)),
        "ColorValue.vix" => ("Color", sp.map(|p| SensorRead::Color(p, ColorMode::Color))),
        "ColorReflectedIntensity.vix" => (
            "Value",
            sp.map(|p| SensorRead::Color(p, ColorMode::Reflected)),
        ),
        "ColorAmbientIntensity.vix" => (
            "Value",
            sp.map(|p| SensorRead::Color(p, ColorMode::Ambient)),
        ),
        "DistanceCM.vix" => (
            "Distance",
            sp.map(|p| SensorRead::Ultrasonic(p, UltrasonicMode::Cm)),
        ),
        "DistanceInches.vix" => (
            "DistanceInches",
            sp.map(|p| SensorRead::Ultrasonic(p, UltrasonicMode::Inches)),
        ),
        "GyroDegrees.vix" => ("Angle", sp.map(|p| SensorRead::Gyro(p, GyroMode::Angle))),
        "GyroRate.vix" => ("Rate", sp.map(|p| SensorRead::Gyro(p, GyroMode::Rate))),
        "IRProximity.vix" => ("Proximity", sp.map(SensorRead::InfraredProximity)),
        "ButtonValue.vix" => ("Value", Some(SensorRead::ButtonId)),
        "RotationValue.vix" => (
            "Degrees",
            mp.map(|p| SensorRead::Motor(p, MotorReading::Degrees)),
        ),
        "RotationValueRotations.vix" => (
            "Rotations",
            mp.map(|p| SensorRead::Motor(p, MotorReading::Rotations)),
        ),
        "MotorSpeedSensor.vix" => (
            "Speed",
            mp.map(|p| SensorRead::Motor(p, MotorReading::Speed)),
        ),
        _ => return None,
    })
}

fn is_value_target(t: &str) -> bool {
    t.starts_with("X3.Lib:GlobalGet")
        || t.starts_with("X3.Lib:GlobalConst")
        || t.contains("MathEquation")
        || t.starts_with("Arithmetic_")
        || t.starts_with("Round_")
        || t.starts_with("Comparison_")
        || t.starts_with("Boolean_")
        || matches!(
            t,
            "InsideRange.vix"
                | "OutsideRange.vix"
                | "RandomSingle.vix"
                | "RandomBoolean.vix"
                | "ConcatenateStrings.vix"
                | "ArrayReadAtIndex.vix"
                | "ArrayGetSize.vix"
                | "ArrayWriteAtIndex.vix"
                | "ArrayBuild.vix"
                | "TimerValue.vix"
        )
        || measure(t, "").is_some()
}

/// Flag input of an action block (Brake, Fill, Invert, Clear Screen, Pulse).
enum Flag {
    Const(bool),
    Wired(Expr),
}

struct Imp<'s> {
    src: &'s str,
    vars: Vec<VarDecl>,
    types: HashMap<String, Type>,
    warnings: Vec<String>,
    temps: u32,
    loops: Vec<String>,
    leading: bool,
    hoisted: HashSet<String>,
    medium: HashSet<MotorPort>,
}

type Stmts = Vec<Stmt>;

impl<'s> Imp<'s> {
    fn warn(&mut self, s: String) {
        if !self.warnings.contains(&s) {
            self.warnings.push(s);
        }
    }

    fn declare(&mut self, name: &str, ty: Type) {
        let init = match ty {
            Type::Number => Literal::Number(0.0),
            Type::Bool => Literal::Bool(false),
            Type::Text => Literal::Text(String::new()),
            Type::NumberArray => Literal::NumberArray(vec![]),
        };
        self.vars.push(VarDecl {
            id: BlockId(0),
            span: Span::default(),
            name: name.to_string(),
            init,
            comments: vec![],
        });
        self.types.insert(name.to_string(), ty);
    }

    /// A variable used by a block: declared (Project.lvprojx) or added with a warning.
    fn use_var(&mut self, name: &str, ty: Type) -> String {
        match self.types.get(name) {
            Some(t) if *t == ty => {}
            Some(t) => self.warn(format!(
                "ev3g.var_type: variable `{name}` is declared as {} but used as {}",
                t.keyword(),
                ty.keyword()
            )),
            None => {
                self.warn(format!(
                    "ev3g.var_undeclared: variable `{name}` was not declared in Project.lvprojx"
                ));
                self.declare(name, ty);
            }
        }
        name.to_string()
    }

    fn temp(&mut self, ty: Type) -> String {
        loop {
            self.temps += 1;
            let n = format!("_t{}", self.temps);
            if !self.types.contains_key(&n) {
                self.declare(&n, ty);
                return n;
            }
        }
    }

    fn emit(&mut self, s: &mut St, stmt: Stmt) {
        self.leading = false;
        s.out.push(stmt);
    }

    /// Stores a live value in a temporary variable (statement emitted now).
    fn materialize(&mut self, s: &mut St, key: &Key) {
        let Some(slot) = s.vals.get(key) else { return };
        let (ty, e) = match &slot.v {
            V::Num(e) => (Type::Number, e.clone()),
            V::Bool(e) => (Type::Bool, e.clone()),
            V::Text(e) => (Type::Text, e.clone()),
            V::Arr(Arr::Var(v)) => (Type::NumberArray, var(v)),
            _ => return,
        };
        if matches!(
            e.kind,
            ExprKind::Var(_) | ExprKind::Number(_) | ExprKind::Bool(_) | ExprKind::Text(_)
        ) && ty != Type::NumberArray
        {
            return;
        }
        let t = self.temp(ty);
        self.emit(
            s,
            st(StmtKind::Set {
                var: t.clone(),
                value: e,
            }),
        );
        if let Some(slot) = s.vals.get_mut(key) {
            slot.v = match ty {
                Type::Number => V::Num(var(&t)),
                Type::Bool => V::Bool(var(&t)),
                Type::Text => V::Text(var(&t)),
                Type::NumberArray => V::Arr(Arr::Var(t)),
            };
        }
    }

    /// Before a statement writing `writes` runs: keep live values that would change.
    fn before(&mut self, s: &mut St, writes: &HashSet<String>) {
        let keys: Vec<Key> = s
            .vals
            .iter()
            .filter(|(_, sl)| sl.left > 0)
            .map(|(k, _)| k.clone())
            .collect();
        for k in keys {
            let need = match &s.vals[&k].v {
                V::Num(e) | V::Bool(e) | V::Text(e) => {
                    !is_pure(e) || deps(e).iter().any(|d| writes.contains(d))
                }
                V::Arr(Arr::Var(v)) => writes.contains(v),
                _ => false,
            };
            if need {
                self.materialize(s, &k);
            }
        }
    }

    fn push(&mut self, s: &mut St, stmts: Stmts) {
        let w = written_vars(&stmts);
        self.before(s, &w);
        for x in stmts {
            self.emit(s, x);
        }
    }

    fn set_out(&mut self, xs: &XScope, s: &mut St, node: &str, term: &str, v: V) {
        let key = (node.to_string(), term.to_string());
        let left = xs
            .dsts
            .get(&key)
            .map(|d| d.iter().filter(|(n, _)| s.members.contains(n)).count())
            .unwrap_or(0);
        if left > 0 {
            s.vals.insert(key, Slot { v, left });
        }
    }

    fn bool_to_num(&mut self, s: &mut St, cond: Expr) -> Expr {
        let t = self.temp(Type::Number);
        self.emit(
            s,
            st(StmtKind::Set {
                var: t.clone(),
                value: num(0.0),
            }),
        );
        self.emit(
            s,
            st(StmtKind::If {
                cond,
                then_body: vec![st(StmtKind::Set {
                    var: t.clone(),
                    value: num(1.0),
                })],
                else_body: vec![],
            }),
        );
        var(&t)
    }

    /// Takes one use of a data wire's value.
    fn take(&mut self, s: &mut St, key: &Key, want: Want) -> Expr {
        let Some(slot) = s.vals.get_mut(key) else {
            self.warn(format!(
                "ev3g.wire_unresolved: data wire from {}:{} could not be resolved",
                key.0,
                unescape(&key.1)
            ));
            return default(want);
        };
        slot.left = slot.left.saturating_sub(1);
        let left = slot.left;
        let impure = match &slot.v {
            V::Num(e) | V::Bool(e) | V::Text(e) => !is_pure(e),
            _ => false,
        };
        if impure && left > 0 {
            self.materialize(s, key);
        }
        let v = s.vals.get(key).map(|sl| sl.v.clone()).unwrap_or(V::Unknown);
        match (v, want) {
            (V::Num(e), Want::Num | Want::Text)
            | (V::Bool(e), Want::Bool | Want::Text)
            | (V::Text(e), Want::Text) => e,
            (V::Bool(e), Want::Num) => self.bool_to_num(s, e),
            (V::Num(e), Want::Bool) => bin(BinOp::Ne, e, num(0.0)),
            (V::Text(_), _) => {
                self.warn("ev3g.wire_text: a text wire into a number/logic input was replaced by its default".into());
                default(want)
            }
            (V::Arr(_), _) | (V::Unknown, _) => {
                self.warn(format!(
                    "ev3g.wire_unresolved: data wire from {}:{} could not be resolved",
                    key.0,
                    unescape(&key.1)
                ));
                default(want)
            }
        }
    }

    fn take_arr(&mut self, s: &mut St, key: &Key) -> Option<Arr> {
        let slot = s.vals.get_mut(key)?;
        slot.left = slot.left.saturating_sub(1);
        match &slot.v {
            V::Arr(a) => Some(a.clone()),
            _ => None,
        }
    }

    fn input(&mut self, xs: &XScope, s: &mut St, el: XNode, term: &str, want: Want) -> Expr {
        let id = el.attribute("Id").unwrap_or("");
        if let Some(src) = xs.feed.get(&(id.to_string(), term.to_string())).cloned() {
            return self.take(s, &src, want);
        }
        let c = cv(el, term).unwrap_or("");
        match want {
            Want::Num => num(parse_num(c).unwrap_or(0.0)),
            Want::Bool => ex(ExprKind::Bool(c.eq_ignore_ascii_case("true"))),
            Want::Text => ex(ExprKind::Text(if c == WIRED_TEXT {
                String::new()
            } else {
                c.to_string()
            })),
        }
    }

    fn wired(&self, xs: &XScope, el: XNode, term: &str) -> bool {
        xs.feed.contains_key(&(
            el.attribute("Id").unwrap_or("").to_string(),
            term.to_string(),
        ))
    }

    fn flag(&mut self, xs: &XScope, s: &mut St, el: XNode, term: &str) -> Flag {
        if self.wired(xs, el, term) {
            Flag::Wired(self.input(xs, s, el, term, Want::Bool))
        } else {
            Flag::Const(cv(el, term).is_some_and(|c| c.eq_ignore_ascii_case("true")))
        }
    }

    /// Builds the statements for constant flags, or an if/else when exactly one flag is wired.
    fn with_flags(&mut self, flags: Vec<Flag>, build: impl Fn(&[bool]) -> Stmts) -> Option<Stmts> {
        let wired: Vec<usize> = flags
            .iter()
            .enumerate()
            .filter(|(_, f)| matches!(f, Flag::Wired(_)))
            .map(|(i, _)| i)
            .collect();
        let mut vals: Vec<bool> = flags
            .iter()
            .map(|f| matches!(f, Flag::Const(true)))
            .collect();
        match wired.len() {
            0 => Some(build(&vals)),
            1 => {
                let i = wired[0];
                let Flag::Wired(cond) = &flags[i] else {
                    return None;
                };
                vals[i] = true;
                let t = build(&vals);
                vals[i] = false;
                let f = build(&vals);
                Some(vec![st(StmtKind::If {
                    cond: cond.clone(),
                    then_body: t,
                    else_body: f,
                })])
            }
            _ => None,
        }
    }

    fn raw(&mut self, el: XNode, extra: Option<XNode>) -> Stmt {
        let mut xml = self.src[el.range()].to_string();
        if let Some(e2) = extra {
            xml.push('\n');
            xml.push_str(&self.src[e2.range()]);
        }
        let target = el
            .attribute("Target")
            .map(|t| t.to_string())
            .unwrap_or_else(|| el.tag_name().name().to_string());
        self.warn(format!(
            "ev3g.unsupported: {} kept as an EV3-G block (no IR equivalent)",
            unescape(&target)
        ));
        st(StmtKind::Unsupported { target, xml })
    }

    /// Unsupported block: its data inputs are consumed (and lost), its outputs unknown.
    fn unsupported(&mut self, xs: &XScope, s: &mut St, el: XNode, extra: Option<XNode>) {
        let id = el.attribute("Id").unwrap_or("").to_string();
        for t in direct_terminals(el) {
            let tid = t.attribute("Id").unwrap_or("").to_string();
            let key = (id.clone(), tid.clone());
            if let Some(src) = xs.feed.get(&key).cloned() {
                let _ = self.take(s, &src, Want::Text);
                self.warn(format!(
                    "ev3g.wire_lost: data wire into unsupported {} was dropped",
                    tgt(el)
                ));
            }
            if t.attribute("Direction") == Some("Output") {
                self.set_out(xs, s, &id, &tid, V::Unknown);
            }
        }
        let r = self.raw(el, extra);
        let all: HashSet<String> = self.types.keys().cloned().collect();
        self.before(s, &all);
        self.emit(s, r);
    }

    // ------------------------------------------------------------------ chains
    fn chain(&mut self, xs: &XScope, s: &mut St, chain: &[String]) {
        for id in chain {
            let Some(el) = xs.nodes.get(id).copied() else {
                continue;
            };
            let t = tgt(el);
            let hoistable = t.starts_with("X3.Lib:GlobalSet") || is_value_target(&t);
            if !hoistable || el.tag_name().name() != "ConfigurableMethodCall" {
                self.leading = false;
            }
            match el.tag_name().name() {
                "ConfigurableMethodCall" | "ConfigurableWaitFor" => self.block(xs, s, el),
                "ConfigurableWhileLoop" => match self.import_loop(el) {
                    Some(stmts) => self.push(s, stmts),
                    None => self.unsupported(xs, s, el, None),
                },
                "PairedConfigurableMethodCall" => {
                    let structure = el
                        .attribute("PairedStructure")
                        .and_then(|p| xs.nodes.get(p).copied());
                    match self.import_switch(xs, s, el, structure) {
                        Some(stmts) => self.push(s, stmts),
                        None => self.unsupported(xs, s, el, structure),
                    }
                }
                "StartBlock" | "SequenceNode" => {}
                _ => self.unsupported(xs, s, el, None),
            }
        }
    }

    fn case_body(&mut self, case: XNode) -> Stmts {
        let xs = XScope::new(case);
        let mut start = None;
        let mut end = None;
        for (id, n) in &xs.nodes {
            if n.tag_name().name() == "SequenceNode" {
                let out = direct_terminals(*n)
                    .iter()
                    .any(|t| t.attribute("Direction") == Some("Output"));
                if out {
                    start = Some(id.clone());
                } else {
                    end = Some(id.clone());
                }
            }
        }
        let Some(start) = start else { return vec![] };
        let chain = xs.chain(&start, end.as_deref());
        let mut s = St::new(chain.clone());
        self.chain(&xs, &mut s, &chain);
        s.out
    }

    fn import_loop(&mut self, el: XNode) -> Option<Stmts> {
        let xs = XScope::new(el);
        let index_id = xs
            .builtin
            .get("LoopIndex")
            .cloned()
            .unwrap_or_else(|| "n0".into());
        let stop_id = xs.builtin.get("StopCondition").cloned()?;
        let stop = *xs.nodes.get(&stop_id)?;
        let stop_t = tgt(stop);
        let known = matches!(
            stop_t.as_str(),
            "StopIfTrue.vix" | "StopNever.vix" | "StopAfterNumberIterations.vix"
        ) || COMPARES.contains(&stop_t.as_str());
        if !known {
            return None;
        }
        let name = el.attribute("InterruptName").unwrap_or("01").to_string();
        let chain = xs.chain(&index_id, Some(&stop_id));
        let mut members = chain.clone();
        members.push(stop_id.clone());
        let mut s = St::new(members);
        let mut prelude = vec![];
        let idx_key = (index_id.clone(), "Loop\\ Index".to_string());
        let index_var = if xs.dsts.contains_key(&idx_key) {
            let n = self.temp(Type::Number);
            prelude.push(st(StmtKind::Set {
                var: n.clone(),
                value: num(0.0),
            }));
            self.set_out(&xs, &mut s, &index_id, "Loop\\ Index", V::Num(var(&n)));
            Some(n)
        } else {
            None
        };
        let incr = |n: &str| {
            st(StmtKind::Set {
                var: n.to_string(),
                value: bin(BinOp::Add, var(n), num(1.0)),
            })
        };
        self.loops.push(name);
        let result = (|| -> Option<Stmt> {
            if stop_t == "StopIfTrue.vix" && index_var.is_none() {
                if let Some(stmt) = self.pre_checked(&xs, &mut s, &chain, &stop_id) {
                    return Some(stmt);
                }
            }
            self.chain(&xs, &mut s, &chain);
            let mut body = std::mem::take(&mut s.out);
            let stmt = match stop_t.as_str() {
                "StopNever.vix" => {
                    if let Some(n) = &index_var {
                        body.push(incr(n));
                    }
                    StmtKind::Forever { body }
                }
                "StopAfterNumberIterations.vix" => {
                    let count = self.input(&xs, &mut s, stop, "Iterations\\ To\\ Run", Want::Num);
                    body.append(&mut s.out);
                    if let Some(n) = &index_var {
                        body.push(incr(n));
                    }
                    StmtKind::Repeat { count, body }
                }
                _ => {
                    let cond = if stop_t == "StopIfTrue.vix" {
                        self.input(&xs, &mut s, stop, "Do\\ Stop", Want::Bool)
                    } else {
                        self.compare_expr(&xs, &mut s, stop)?.0
                    };
                    body.append(&mut s.out);
                    if body.is_empty() && index_var.is_none() {
                        match cond.kind {
                            ExprKind::Bool(true) => {
                                return Some(st(StmtKind::Comment(String::new())))
                            }
                            ExprKind::Bool(false) => StmtKind::Forever { body },
                            _ => StmtKind::Wait(Wait::Until(cond)),
                        }
                    } else {
                        body.push(st(StmtKind::If {
                            cond,
                            then_body: vec![st(StmtKind::Break)],
                            else_body: vec![],
                        }));
                        if let Some(n) = &index_var {
                            body.push(incr(n));
                        }
                        StmtKind::Forever { body }
                    }
                }
            };
            Some(st(stmt))
        })();
        self.loops.pop();
        let stmt = result?;
        if matches!(&stmt.kind, StmtKind::Comment(c) if c.is_empty()) {
            return Some(prelude);
        }
        prelude.push(stmt);
        Some(prelude)
    }

    /// The exporter's pre-checked loop: `loop { s = cond; switch s { True: {} False: body } } until s`.
    fn pre_checked(
        &mut self,
        xs: &XScope,
        s: &mut St,
        chain: &[String],
        stop_id: &str,
    ) -> Option<Stmt> {
        let last = chain.last()?;
        let sel = *xs.nodes.get(last)?;
        if sel.tag_name().name() != "PairedConfigurableMethodCall"
            || tgt(sel) != "CaseSelector_Boolean.vix"
        {
            return None;
        }
        let src = xs.feed.get(&(last.clone(), "Boolean".to_string()))?.clone();
        if xs.feed.get(&(stop_id.to_string(), "Do\\ Stop".to_string())) != Some(&src) {
            return None;
        }
        let before = &chain[..chain.len() - 1];
        let value_like =
            |t: &str| is_value_target(t) || (COMPARES.contains(&t) && t != "TouchCompare.vix");
        if !before.iter().all(|id| {
            xs.nodes.get(id).is_some_and(|n| {
                n.tag_name().name() == "ConfigurableMethodCall" && value_like(&tgt(*n))
            })
        }) {
            return None;
        }
        let structure = *xs.nodes.get(sel.attribute("PairedStructure")?)?;
        let cases: Vec<XNode> = structure
            .children()
            .filter(|c| c.is_element() && c.tag_name().name().ends_with(".Case"))
            .collect();
        let tcase = cases
            .iter()
            .find(|c| c.attribute("Pattern") == Some("True"))?;
        let fcase = cases
            .iter()
            .find(|c| c.attribute("Pattern") == Some("False"))?;
        if !self.case_body(*tcase).is_empty() {
            return None;
        }
        self.chain(xs, s, before);
        if !s.out.is_empty() {
            return None;
        }
        let cond = match s.vals.get(&src).map(|sl| sl.v.clone()) {
            Some(V::Bool(e)) => e,
            _ => return None,
        };
        let body = self.case_body(*fcase);
        Some(st(match cond.kind {
            ExprKind::Unary { op: UnOp::Not, arg } => StmtKind::While { cond: *arg, body },
            _ => StmtKind::RepeatUntil { cond, body },
        }))
    }

    fn import_switch(
        &mut self,
        xs: &XScope,
        s: &mut St,
        sel: XNode,
        structure: Option<XNode>,
    ) -> Option<Stmts> {
        let structure = structure?;
        let cases: Vec<XNode> = structure
            .children()
            .filter(|c| c.is_element() && c.tag_name().name().ends_with(".Case"))
            .collect();
        let def = structure.attribute("Default").unwrap_or("");
        let t = tgt(sel);
        let find = |p: &str| {
            cases
                .iter()
                .find(|c| c.attribute("Pattern") == Some(p))
                .copied()
        };
        if t == "CaseSelector_Boolean.vix" || COMPARES.contains(&t.as_str()) {
            let cond = if t == "CaseSelector_Boolean.vix" {
                self.input(xs, s, sel, "Boolean", Want::Bool)
            } else {
                self.compare_expr(xs, s, sel)?.0
            };
            let then_body = find("True").map(|c| self.case_body(c)).unwrap_or_default();
            let else_body = find("False").map(|c| self.case_body(c)).unwrap_or_default();
            return Some(vec![st(StmtKind::If {
                cond,
                then_body,
                else_body,
            })]);
        }
        let (value, text) = match t.as_str() {
            "CaseSelector_Numeric.vix" => (self.input(xs, s, sel, "Number", Want::Num), false),
            "CaseSelector_String.vix" => (self.input(xs, s, sel, "String", Want::Text), true),
            _ => {
                let port = cv(sel, "Port")
                    .or_else(|| cv(sel, "MotorPort"))
                    .unwrap_or("");
                let (_, sr) = measure(&t, port)?;
                (sensor(sr?), false)
            }
        };
        let mut pre = vec![];
        let value = if matches!(
            value.kind,
            ExprKind::Var(_) | ExprKind::Number(_) | ExprKind::Text(_)
        ) {
            value
        } else {
            let n = self.temp(if text { Type::Text } else { Type::Number });
            pre.push(st(StmtKind::Set {
                var: n.clone(),
                value,
            }));
            var(&n)
        };
        let mut default_body = vec![];
        let mut arms = vec![];
        for c in &cases {
            let body = self.case_body(*c);
            if c.attribute("Id") == Some(def) {
                default_body = body;
                continue;
            }
            let pat = c.attribute("Pattern").unwrap_or("");
            let lit = if text {
                ex(ExprKind::Text(pat.trim_matches('"').to_string()))
            } else {
                match parse_num(pat) {
                    Some(v) => num(v),
                    None => {
                        self.warn(format!("ev3g.switch_pattern: case `{pat}` skipped"));
                        continue;
                    }
                }
            };
            arms.push((lit, body));
        }
        let mut acc = default_body;
        for (lit, body) in arms.into_iter().rev() {
            acc = vec![st(StmtKind::If {
                cond: bin(BinOp::Eq, value.clone(), lit),
                then_body: body,
                else_body: acc,
            })];
        }
        pre.extend(acc);
        Some(pre)
    }

    /// Condition (and measured value) of a sensor Compare block.
    fn compare_expr(
        &mut self,
        xs: &XScope,
        s: &mut St,
        el: XNode,
    ) -> Option<(Expr, Option<(&'static str, Expr)>)> {
        let t = tgt(el);
        let port = cv(el, "Port").or_else(|| cv(el, "MotorPort")).unwrap_or("");
        match t.as_str() {
            "TouchCompare.vix" => {
                let p = sensor_port(port)?;
                let e = sensor(SensorRead::Touch(p));
                let c = match cv(el, "Pressed\\,\\ Released\\ or\\ Bumped")? {
                    "1" => e.clone(),
                    "0" => not(e.clone()),
                    _ => return None,
                };
                Some((c, Some(("Value", e))))
            }
            "ButtonCompare.vix" => {
                let ids = parse_list(cv(el, "Buttons")?)?;
                let btn = |i: f64| -> Option<Button> {
                    Some(match i as i64 {
                        1 => Button::Left,
                        2 => Button::Center,
                        3 => Button::Right,
                        4 => Button::Up,
                        5 => Button::Down,
                        _ => return None,
                    })
                };
                let mut set: Vec<i64> = ids.iter().map(|v| *v as i64).collect();
                set.sort();
                set.dedup();
                let e = if set == [1, 2, 3, 4, 5] {
                    sensor(SensorRead::Button(Button::Any))
                } else {
                    let mut acc: Option<Expr> = None;
                    for i in &ids {
                        let b = sensor(SensorRead::Button(btn(*i)?));
                        acc = Some(match acc {
                            None => b,
                            Some(a) => bin(BinOp::Or, a, b),
                        });
                    }
                    acc?
                };
                let c = match cv(el, "Action")? {
                    "1" => e,
                    "0" => not(e),
                    _ => return None,
                };
                Some((c, Some(("Value", sensor(SensorRead::ButtonId)))))
            }
            "ColorCompare.vix" => {
                let p = sensor_port(port)?;
                let colors = parse_list(cv(el, "Set\\ of\\ colors")?)?;
                let m = sensor(SensorRead::Color(p, ColorMode::Color));
                let mut acc: Option<Expr> = None;
                for k in colors {
                    let c = bin(BinOp::Eq, m.clone(), num(k));
                    acc = Some(match acc {
                        None => c,
                        Some(a) => bin(BinOp::Or, a, c),
                    });
                }
                Some((acc?, Some(("Color", m))))
            }
            _ => {
                let (m, out, th): (SensorRead, &'static str, &str) = match t.as_str() {
                    "ColorReflectedIntensityCompare.vix" => (
                        SensorRead::Color(sensor_port(port)?, ColorMode::Reflected),
                        "Value",
                        "Threshold",
                    ),
                    "ColorAmbientIntensityCompare.vix" => (
                        SensorRead::Color(sensor_port(port)?, ColorMode::Ambient),
                        "Value",
                        "Threshold",
                    ),
                    "DistanceCMCompare.vix" => (
                        SensorRead::Ultrasonic(sensor_port(port)?, UltrasonicMode::Cm),
                        "Distance",
                        "Threshold",
                    ),
                    "DistanceInchesCompare.vix" => (
                        SensorRead::Ultrasonic(sensor_port(port)?, UltrasonicMode::Inches),
                        "DistanceInches",
                        "Threshold",
                    ),
                    "GyroAngleCompare.vix" => (
                        SensorRead::Gyro(sensor_port(port)?, GyroMode::Angle),
                        "Angle",
                        "Threshold",
                    ),
                    "GyroRateCompare.vix" => (
                        SensorRead::Gyro(sensor_port(port)?, GyroMode::Rate),
                        "Rate",
                        "Threshold",
                    ),
                    "IRProximityCompare.vix" => (
                        SensorRead::InfraredProximity(sensor_port(port)?),
                        "Proximity",
                        "Threshold",
                    ),
                    "TimerCompare.vix" => {
                        let tm = parse_num(cv(el, "Timer")?)? as u8;
                        (SensorRead::Timer(tm), "Timer\\ Value", "Threshold")
                    }
                    "RotationDegreesCompare.vix" => (
                        SensorRead::Motor(motor_port(port)?, MotorReading::Degrees),
                        "Degrees",
                        "ThresholdDegrees",
                    ),
                    "RotationRotationsCompare.vix" => (
                        SensorRead::Motor(motor_port(port)?, MotorReading::Rotations),
                        "Rotations",
                        "ThresholdRotations",
                    ),
                    "MotorSpeedCompare.vix" => (
                        SensorRead::Motor(motor_port(port)?, MotorReading::Speed),
                        "Speed",
                        "ThresholdSpeed",
                    ),
                    _ => return None,
                };
                if self.wired(xs, el, "Comparison") {
                    return None;
                }
                let op = match cv(el, "Comparison")? {
                    "0" => BinOp::Eq,
                    "1" => BinOp::Ne,
                    "2" => BinOp::Gt,
                    "3" => BinOp::Ge,
                    "4" => BinOp::Lt,
                    "5" => BinOp::Le,
                    _ => return None,
                };
                let thr = self.input(xs, s, el, th, Want::Num);
                Some((bin(op, sensor(m), thr), Some((out, sensor(m)))))
            }
        }
    }

    // ------------------------------------------------------------------ blocks
    fn block(&mut self, xs: &XScope, s: &mut St, el: XNode) {
        let t = tgt(el);
        let id = el.attribute("Id").unwrap_or("").to_string();
        let tag = el.tag_name().name();
        if tag == "ConfigurableMethodCall" && is_value_target(&t) {
            if !self.value_block(xs, s, el, &t, &id) {
                self.unsupported(xs, s, el, None);
            }
            return;
        }
        if tag == "ConfigurableMethodCall" && COMPARES.contains(&t.as_str()) {
            match self.compare_expr(xs, s, el) {
                Some((c, m)) => {
                    self.set_out(xs, s, &id, "Result", V::Bool(c));
                    if let Some((term, e)) = m {
                        let key = (id.clone(), term.to_string());
                        if xs.dsts.contains_key(&key) {
                            let v = if t == "TouchCompare.vix" {
                                let e = self.bool_to_num(s, e);
                                V::Num(e)
                            } else {
                                V::Num(e)
                            };
                            self.set_out(xs, s, &id, term, v);
                        }
                    }
                }
                None => self.unsupported(xs, s, el, None),
            }
            return;
        }
        match self.statement(xs, s, el, &t, tag) {
            Some(stmts) => self.push(s, stmts),
            None => self.unsupported(xs, s, el, None),
        }
    }

    /// Data operation: computes its outputs. `false` = unsupported.
    fn value_block(&mut self, xs: &XScope, s: &mut St, el: XNode, t: &str, id: &str) -> bool {
        let nm = |el: XNode| cv(el, "name").unwrap_or("").to_string();
        let out = |me: &mut Self, s: &mut St, term: &str, v: V| me.set_out(xs, s, id, term, v);
        match t {
            "X3.Lib:GlobalGetSingle" => {
                let n = self.use_var(&nm(el), Type::Number);
                out(self, s, "valueOut", V::Num(var(&n)));
            }
            "X3.Lib:GlobalGetBoolean" => {
                let n = self.use_var(&nm(el), Type::Bool);
                out(self, s, "valueOut", V::Bool(var(&n)));
            }
            "X3.Lib:GlobalGetString" => {
                let n = self.use_var(&nm(el), Type::Text);
                out(self, s, "valueOut", V::Text(var(&n)));
            }
            "X3.Lib:GlobalGetNumericArray" => {
                let n = self.use_var(&nm(el), Type::NumberArray);
                out(self, s, "valueOut", V::Arr(Arr::Var(n)));
            }
            "X3.Lib:GlobalConstSingle" => {
                let v = parse_num(cv(el, "valueIn").unwrap_or("0")).unwrap_or(0.0);
                out(self, s, "valueOut", V::Num(num(v)));
            }
            "X3.Lib:GlobalConstBoolean" => {
                let v = cv(el, "valueIn").unwrap_or("").eq_ignore_ascii_case("true");
                out(self, s, "valueOut", V::Bool(ex(ExprKind::Bool(v))));
            }
            "X3.Lib:GlobalConstString" => {
                let v = cv(el, "valueIn").unwrap_or("").to_string();
                out(self, s, "valueOut", V::Text(ex(ExprKind::Text(v))));
            }
            "X3.Lib:GlobalConstNumericArray" => {
                let Some(v) = parse_list(cv(el, "valueIn").unwrap_or("[]")) else {
                    return false;
                };
                out(self, s, "valueOut", V::Arr(Arr::Lit(v)));
            }
            _ if t.contains("MathEquation") => {
                let text = cv(el, "Equation").unwrap_or("");
                let eq = match equation::parse(text) {
                    Ok(e) => e,
                    Err(e) => {
                        self.warn(format!("ev3g.equation: `{text}`: {e}"));
                        return false;
                    }
                };
                // uses of each input in the IR expression (min/max patterns use their args once)
                let holders: Vec<Expr> = (0..4).map(|k| var(&format!("\u{1}{k}"))).collect();
                let shape = eq_to_expr(&eq, &holders);
                let mut uses = [0usize; 4];
                walk_expr(&shape, &mut |x| {
                    if let ExprKind::Var(n) = &x.kind {
                        if let Some(k) = n
                            .strip_prefix('\u{1}')
                            .and_then(|d| d.parse::<usize>().ok())
                        {
                            uses[k] += 1;
                        }
                    }
                });
                let mut ins: Vec<Expr> = vec![];
                for (k, term) in equation::INPUT_TERMS.iter().enumerate() {
                    let mut e = self.input(xs, s, el, term, Want::Num);
                    if uses[k] > 1 && !is_pure(&e) {
                        let n = self.temp(Type::Number);
                        self.emit(
                            s,
                            st(StmtKind::Set {
                                var: n.clone(),
                                value: e,
                            }),
                        );
                        e = var(&n);
                    }
                    ins.push(e);
                }
                let e = eq_to_expr(&eq, &ins);
                out(self, s, "Result", V::Num(e));
            }
            "Arithmetic_Add.vix"
            | "Arithmetic_Subtract.vix"
            | "Arithmetic_Multiply.vix"
            | "Arithmetic_Divide.vix" => {
                let x = self.input(xs, s, el, "X", Want::Num);
                let y = self.input(xs, s, el, "Y", Want::Num);
                let op = match t {
                    "Arithmetic_Add.vix" => BinOp::Add,
                    "Arithmetic_Subtract.vix" => BinOp::Sub,
                    "Arithmetic_Multiply.vix" => BinOp::Mul,
                    _ => BinOp::Div,
                };
                out(self, s, "Result", V::Num(bin(op, x, y)));
            }
            "Arithmetic_AbsoluteValue.vix" | "Arithmetic_SquareRoot.vix" => {
                let x = self.input(xs, s, el, "X", Want::Num);
                let f = if t == "Arithmetic_AbsoluteValue.vix" {
                    MathFunc::Abs
                } else {
                    MathFunc::Sqrt
                };
                out(self, s, "Result", V::Num(func(f, vec![x])));
            }
            "Arithmetic_Power.vix" => {
                let x = self.input(xs, s, el, "Base", Want::Num);
                let y = self.input(xs, s, el, "Exponent", Want::Num);
                out(self, s, "Result", V::Num(bin(BinOp::Pow, x, y)));
            }
            "Round_Nearest.vix" | "Round_Up.vix" | "Round_Down.vix" => {
                let x = self.input(xs, s, el, "Input", Want::Num);
                let f = match t {
                    "Round_Nearest.vix" => MathFunc::Round,
                    "Round_Up.vix" => MathFunc::Ceil,
                    _ => MathFunc::Floor,
                };
                out(self, s, "Output\\ Result", V::Num(func(f, vec![x])));
            }
            _ if t.starts_with("Comparison_") => {
                let x = self.input(xs, s, el, "x", Want::Num);
                let y = self.input(xs, s, el, "y", Want::Num);
                let op = match t {
                    "Comparison_Equal.vix" => BinOp::Eq,
                    "Comparison_NotEqual.vix" => BinOp::Ne,
                    "Comparison_Greater.vix" => BinOp::Gt,
                    "Comparison_GreaterEqual.vix" => BinOp::Ge,
                    "Comparison_Less.vix" => BinOp::Lt,
                    "Comparison_LessEqual.vix" => BinOp::Le,
                    _ => return false,
                };
                out(self, s, "Result", V::Bool(bin(op, x, y)));
            }
            "Boolean_And.vix" | "Boolean_Or.vix" | "Boolean_XOr.vix" => {
                let a = self.input(xs, s, el, "A", Want::Bool);
                let b = self.input(xs, s, el, "B", Want::Bool);
                let op = match t {
                    "Boolean_And.vix" => BinOp::And,
                    "Boolean_Or.vix" => BinOp::Or,
                    _ => BinOp::Ne,
                };
                out(self, s, "Result", V::Bool(bin(op, a, b)));
            }
            "Boolean_Not.vix" => {
                let a = self.input(xs, s, el, "A", Want::Bool);
                let r = match a.kind {
                    ExprKind::Binary {
                        op: BinOp::Ne,
                        lhs,
                        rhs,
                    } if is_bool_expr(&lhs, &self.types) => bin(BinOp::Eq, *lhs, *rhs),
                    k => not(ex(k)),
                };
                out(self, s, "Result", V::Bool(r));
            }
            "InsideRange.vix" | "OutsideRange.vix" => {
                let mut v = self.input(xs, s, el, "Test\\ Value", Want::Num);
                if !is_pure(&v) {
                    let n = self.temp(Type::Number);
                    self.emit(
                        s,
                        st(StmtKind::Set {
                            var: n.clone(),
                            value: v,
                        }),
                    );
                    v = var(&n);
                }
                let lo = self.input(xs, s, el, "Lower\\ Bound", Want::Num);
                let hi = self.input(xs, s, el, "Upper\\ Bound", Want::Num);
                let r = if t == "InsideRange.vix" {
                    bin(
                        BinOp::And,
                        bin(BinOp::Ge, v.clone(), lo),
                        bin(BinOp::Le, v, hi),
                    )
                } else {
                    bin(
                        BinOp::Or,
                        bin(BinOp::Lt, v.clone(), lo),
                        bin(BinOp::Gt, v, hi),
                    )
                };
                out(self, s, "Result", V::Bool(r));
            }
            "RandomSingle.vix" => {
                let lo = self.input(xs, s, el, "Lower", Want::Num);
                let hi = self.input(xs, s, el, "Upper", Want::Num);
                out(
                    self,
                    s,
                    "Number",
                    V::Num(func(MathFunc::Random, vec![lo, hi])),
                );
            }
            "RandomBoolean.vix" => {
                let p = self.input(xs, s, el, "Percent\\ True", Want::Num);
                let r = bin(
                    BinOp::Le,
                    func(MathFunc::Random, vec![num(1.0), num(100.0)]),
                    p,
                );
                out(self, s, "Result", V::Bool(r));
            }
            "ConcatenateStrings.vix" => {
                let mut acc = self.input(xs, s, el, "A", Want::Text);
                for term in ["B", "C"] {
                    let w = self.wired(xs, el, term);
                    let e = self.input(xs, s, el, term, Want::Text);
                    if !w && matches!(&e.kind, ExprKind::Text(x) if x.is_empty()) {
                        continue;
                    }
                    acc = bin(BinOp::Add, acc, e);
                }
                let acc = if is_text_expr(&acc, &self.types) {
                    acc
                } else {
                    bin(BinOp::Add, ex(ExprKind::Text(String::new())), acc)
                };
                out(self, s, "Result", V::Text(acc));
            }
            "ArrayReadAtIndex.vix"
            | "ArrayGetSize.vix"
            | "ArrayWriteAtIndex.vix"
            | "ArrayBuild.vix" => {
                let key = (id.to_string(), "arrayInNumeric".to_string());
                let arr = match xs.feed.get(&key).cloned() {
                    Some(src) => self.take_arr(s, &src),
                    None => None,
                };
                let Some(Arr::Var(base)) = arr else {
                    return false;
                };
                match t {
                    "ArrayReadAtIndex.vix" => {
                        let i = self.input(xs, s, el, "Index", Want::Num);
                        out(
                            self,
                            s,
                            "valueOut",
                            V::Num(ex(ExprKind::Index {
                                var: base,
                                index: Box::new(i),
                            })),
                        );
                    }
                    "ArrayGetSize.vix" => {
                        out(self, s, "Size", V::Num(ex(ExprKind::Length { var: base })))
                    }
                    "ArrayWriteAtIndex.vix" => {
                        let i = self.input(xs, s, el, "Index", Want::Num);
                        let v = self.input(xs, s, el, "valueIn", Want::Num);
                        out(self, s, "arrayOutNumeric", V::Arr(Arr::Write(base, i, v)));
                    }
                    _ => {
                        let v = self.input(xs, s, el, "valueIn", Want::Num);
                        out(self, s, "arrayOutNumeric", V::Arr(Arr::Append(base, v)));
                    }
                }
            }
            "TimerValue.vix" => {
                if self.wired(xs, el, "Timer") {
                    return false;
                }
                let Some(tm) = cv(el, "Timer")
                    .and_then(parse_num)
                    .filter(|v| (1.0..=8.0).contains(v))
                else {
                    return false;
                };
                out(
                    self,
                    s,
                    "Timer\\ Value",
                    V::Num(sensor(SensorRead::Timer(tm as u8))),
                );
            }
            _ => {
                let port = cv(el, "Port").or_else(|| cv(el, "MotorPort")).unwrap_or("");
                let Some((term, Some(sr))) = measure(t, port) else {
                    return false;
                };
                let v = if sr.ty() == Type::Bool {
                    V::Bool(sensor(sr))
                } else {
                    V::Num(sensor(sr))
                };
                out(self, s, term, v);
            }
        }
        true
    }

    /// Action / wait / variable write. `None` = unsupported.
    fn statement(
        &mut self,
        xs: &XScope,
        s: &mut St,
        el: XNode,
        t: &str,
        tag: &str,
    ) -> Option<Stmts> {
        let port = cv(el, "MotorPort").unwrap_or("");
        if tag == "ConfigurableWaitFor" {
            if t == "TimeCompare.vix" {
                let e = self.input(xs, s, el, "How\\ Long", Want::Num);
                return Some(vec![st(StmtKind::Wait(Wait::Seconds(e)))]);
            }
            if COMPARES.contains(&t) {
                let (c, _) = self.compare_expr(xs, s, el)?;
                return Some(vec![st(StmtKind::Wait(Wait::Until(c)))]);
            }
            return None;
        }
        let motor = |me: &Self, medium: bool, action: MotorAction| -> Option<Stmts> {
            let p = motor_port(port)?;
            let kind = if medium || me.medium.contains(&p) {
                MotorKind::Medium
            } else {
                MotorKind::Large
            };
            Some(vec![st(StmtKind::Motor(MotorCmd {
                kind,
                port: p,
                action,
            }))])
        };
        match t {
            "X3.Lib:GlobalSetSingle" | "X3.Lib:GlobalSetBoolean" | "X3.Lib:GlobalSetString" => {
                let (ty, want) = match t {
                    "X3.Lib:GlobalSetSingle" => (Type::Number, Want::Num),
                    "X3.Lib:GlobalSetBoolean" => (Type::Bool, Want::Bool),
                    _ => (Type::Text, Want::Text),
                };
                let name = cv(el, "name").unwrap_or("").to_string();
                if name.is_empty() {
                    return None;
                }
                let name = self.use_var(&name, ty);
                let wired = self.wired(xs, el, "valueIn");
                let value = self.input(xs, s, el, "valueIn", want);
                if !wired
                    && self.leading
                    && !self.hoisted.contains(&name)
                    && self.types.get(&name) == Some(&ty)
                {
                    let lit = match &value.kind {
                        ExprKind::Number(v) => Literal::Number(*v),
                        ExprKind::Bool(v) => Literal::Bool(*v),
                        ExprKind::Text(v) => Literal::Text(v.clone()),
                        _ => return Some(vec![st(StmtKind::Set { var: name, value })]),
                    };
                    self.hoist(&name, lit);
                    return Some(vec![]);
                }
                Some(vec![st(StmtKind::Set { var: name, value })])
            }
            "X3.Lib:GlobalSetNumericArray" => {
                let name = cv(el, "name").unwrap_or("").to_string();
                if name.is_empty() {
                    return None;
                }
                let name = self.use_var(&name, Type::NumberArray);
                let key = (
                    el.attribute("Id").unwrap_or("").to_string(),
                    "valueIn".to_string(),
                );
                let arr = match xs.feed.get(&key).cloned() {
                    Some(src) => self.take_arr(s, &src)?,
                    None => Arr::Lit(parse_list(cv(el, "valueIn").unwrap_or("[]"))?),
                };
                let set = |v: &str| {
                    st(StmtKind::Set {
                        var: name.clone(),
                        value: var(v),
                    })
                };
                Some(match arr {
                    Arr::Var(v) => vec![set(&v)],
                    Arr::Write(base, i, v) => {
                        let mut out = vec![];
                        if base != name {
                            out.push(set(&base));
                        }
                        out.push(st(StmtKind::SetIndex {
                            var: name.clone(),
                            index: i,
                            value: v,
                        }));
                        out
                    }
                    Arr::Append(base, v) => {
                        let mut out = vec![];
                        if base != name {
                            out.push(set(&base));
                        }
                        out.push(st(StmtKind::Append {
                            var: name.clone(),
                            value: v,
                        }));
                        out
                    }
                    Arr::Lit(xs2) => {
                        if self.leading && !self.hoisted.contains(&name) {
                            self.hoist(&name, Literal::NumberArray(xs2));
                            vec![]
                        } else {
                            return None;
                        }
                    }
                })
            }
            "MotorUnlimited.vix" | "MediumMotorUnlimited.vix" => {
                let p = self.input(xs, s, el, "Speed", Want::Num);
                motor(self, t.starts_with("Medium"), MotorAction::On { power: p })
            }
            "RawMotorOn.vix" => {
                let p = self.input(xs, s, el, "Power", Want::Num);
                motor(self, false, MotorAction::Raw { power: p })
            }
            "MotorDistance.vix"
            | "MediumMotorDistance.vix"
            | "MotorDistanceRotations.vix"
            | "MediumMotorDistanceRotations.vix"
            | "MotorTime.vix"
            | "MediumMotorTime.vix" => {
                let (unit, term) = if t.contains("Rotations") {
                    (Unit::Rotations, "Rotations")
                } else if t.contains("Time") {
                    (Unit::Seconds, "Seconds")
                } else {
                    (Unit::Degrees, "Degrees")
                };
                let p = self.input(xs, s, el, "Speed", Want::Num);
                let a = self.input(xs, s, el, term, Want::Num);
                let f = self.flag(xs, s, el, "Brake\\ At\\ End");
                let medium = t.starts_with("Medium");
                let p2 = motor_port(port)?;
                let kind = if medium || self.medium.contains(&p2) {
                    MotorKind::Medium
                } else {
                    MotorKind::Large
                };
                self.with_flags(vec![f], |v| {
                    vec![st(StmtKind::Motor(MotorCmd {
                        kind,
                        port: p2,
                        action: MotorAction::OnFor {
                            power: p.clone(),
                            amount: a.clone(),
                            unit,
                            brake: v[0],
                        },
                    }))]
                })
            }
            "MotorStop.vix" | "MediumMotorStop.vix" => {
                let f = self.flag(xs, s, el, "Brake\\ At\\ End");
                let p2 = motor_port(port)?;
                let kind = if t.starts_with("Medium") || self.medium.contains(&p2) {
                    MotorKind::Medium
                } else {
                    MotorKind::Large
                };
                self.with_flags(vec![f], |v| {
                    vec![st(StmtKind::Motor(MotorCmd {
                        kind,
                        port: p2,
                        action: MotorAction::Off { brake: v[0] },
                    }))]
                })
            }
            "RotationReset.vix" => motor(self, false, MotorAction::ResetRotation),
            "MoveTankMode.vix"
            | "MoveTankDistance.vix"
            | "MoveTankDistanceRotations.vix"
            | "MoveTankTime.vix"
            | "MoveTankStop.vix"
            | "MoveUnlimited.vix"
            | "MoveDistance.vix"
            | "MoveDistanceRotations.vix"
            | "MoveTime.vix"
            | "MoveStop.vix" => {
                if self.wired(xs, el, "Ports") {
                    return None;
                }
                let (l, r) = move_ports(cv(el, "Ports")?)?;
                if self.medium.contains(&l) || self.medium.contains(&r) {
                    self.warn(format!("ev3g.move_medium: {t} on a port also used by a medium motor kept as a block"));
                    return None;
                }
                let tank = t.starts_with("MoveTank");
                let style = if tank {
                    MoveStyle::Tank
                } else {
                    MoveStyle::Steer
                };
                let mk = |action: MoveAction| {
                    st(StmtKind::Move(MoveCmd {
                        style,
                        left: l,
                        right: r,
                        action,
                    }))
                };
                if t.ends_with("Stop.vix") {
                    let f = self.flag(xs, s, el, "Brake\\ At\\ End");
                    return self.with_flags(vec![f], |v| vec![mk(MoveAction::Off { brake: v[0] })]);
                }
                let (ta, tb) = if tank {
                    ("Speed\\ Left", "Speed\\ Right")
                } else {
                    ("Steering", "Speed")
                };
                let a = self.input(xs, s, el, ta, Want::Num);
                let b = self.input(xs, s, el, tb, Want::Num);
                if t == "MoveTankMode.vix" || t == "MoveUnlimited.vix" {
                    return Some(vec![mk(MoveAction::On { a, b })]);
                }
                let (unit, term) = if t.contains("Rotations") {
                    (Unit::Rotations, "Rotations")
                } else if t.contains("Time") {
                    (Unit::Seconds, "Seconds")
                } else {
                    (Unit::Degrees, "Degrees")
                };
                let amount = self.input(xs, s, el, term, Want::Num);
                let f = self.flag(xs, s, el, "Brake\\ At\\ End");
                self.with_flags(vec![f], |v| {
                    vec![mk(MoveAction::OnFor {
                        a: a.clone(),
                        b: b.clone(),
                        amount: amount.clone(),
                        unit,
                        brake: v[0],
                    })]
                })
            }
            "DisplayString.vix" => {
                if self.wired(xs, el, "Size") {
                    return None;
                }
                let font = cv(el, "Size")
                    .and_then(parse_num)
                    .unwrap_or(0.0)
                    .clamp(0.0, 2.0) as u8;
                let value = self.input(xs, s, el, "Text", Want::Text);
                let x = self.input(xs, s, el, "X", Want::Num);
                let y = self.input(xs, s, el, "Y", Want::Num);
                let fc = self.flag(xs, s, el, "Clear\\ Screen");
                let fi = self.flag(xs, s, el, "Invert\\ Color");
                self.with_flags(vec![fc, fi], |v| {
                    clear_then(
                        v[0],
                        ScreenCmd::Text {
                            value: value.clone(),
                            x: x.clone(),
                            y: y.clone(),
                            font,
                            invert: v[1],
                        },
                    )
                })
            }
            "DisplayLine.vix" => {
                let x1 = self.input(xs, s, el, "X1", Want::Num);
                let y1 = self.input(xs, s, el, "Y1", Want::Num);
                let x2 = self.input(xs, s, el, "X2", Want::Num);
                let y2 = self.input(xs, s, el, "Y2", Want::Num);
                let fc = self.flag(xs, s, el, "Clear\\ Screen");
                let fi = self.flag(xs, s, el, "Invert\\ Color");
                self.with_flags(vec![fc, fi], |v| {
                    clear_then(
                        v[0],
                        ScreenCmd::Line {
                            x1: x1.clone(),
                            y1: y1.clone(),
                            x2: x2.clone(),
                            y2: y2.clone(),
                            invert: v[1],
                        },
                    )
                })
            }
            "DisplayRect.vix" | "DisplayCircle.vix" => {
                let x = self.input(xs, s, el, "X", Want::Num);
                let y = self.input(xs, s, el, "Y", Want::Num);
                let rect = t == "DisplayRect.vix";
                let (w, h) = if rect {
                    (
                        self.input(xs, s, el, "Width", Want::Num),
                        self.input(xs, s, el, "Height", Want::Num),
                    )
                } else {
                    (self.input(xs, s, el, "Radius", Want::Num), num(0.0))
                };
                let fc = self.flag(xs, s, el, "Clear\\ Screen");
                let ff = self.flag(xs, s, el, "Fill");
                let fi = self.flag(xs, s, el, "Invert\\ Color");
                self.with_flags(vec![fc, ff, fi], |v| {
                    let style = DrawStyle {
                        invert: v[2],
                        fill: v[1],
                    };
                    let cmd = if rect {
                        ScreenCmd::Rect {
                            x: x.clone(),
                            y: y.clone(),
                            w: w.clone(),
                            h: h.clone(),
                            style,
                        }
                    } else {
                        ScreenCmd::Circle {
                            x: x.clone(),
                            y: y.clone(),
                            r: w.clone(),
                            style,
                        }
                    };
                    clear_then(v[0], cmd)
                })
            }
            "DisplayPoint.vix" => {
                let x = self.input(xs, s, el, "X", Want::Num);
                let y = self.input(xs, s, el, "Y", Want::Num);
                let fc = self.flag(xs, s, el, "Clear\\ Screen");
                let fi = self.flag(xs, s, el, "Invert\\ Color");
                self.with_flags(vec![fc, fi], |v| {
                    if v[0] && v[1] {
                        // clear + background pixel = blank screen (the exporter's screen.clear())
                        vec![st(StmtKind::Screen(ScreenCmd::Clear))]
                    } else {
                        clear_then(
                            v[0],
                            ScreenCmd::Pixel {
                                x: x.clone(),
                                y: y.clone(),
                                invert: v[1],
                            },
                        )
                    }
                })
            }
            "DisplayClear.vix" => {
                self.warn(
                    "ev3g.reset_screen: Display \"Reset Screen\" imported as screen.clear()".into(),
                );
                Some(vec![st(StmtKind::Screen(ScreenCmd::Clear))])
            }
            "PlayTone.vix" => {
                if self.wired(xs, el, "Play\\ Type") {
                    return None;
                }
                let wait = match cv(el, "Play\\ Type").unwrap_or("0") {
                    "0" => true,
                    "1" => false,
                    _ => return None,
                };
                let freq = self.input(xs, s, el, "Frequency", Want::Num);
                let seconds = self.input(xs, s, el, "Duration", Want::Num);
                let volume = self.input(xs, s, el, "Volume", Want::Num);
                Some(vec![st(StmtKind::Sound(SoundCmd::Tone {
                    freq,
                    seconds,
                    volume,
                    wait,
                }))])
            }
            "PlaySoundStop.vix" => Some(vec![st(StmtKind::Sound(SoundCmd::Stop))]),
            "LedOn.vix" => {
                if self.wired(xs, el, "Color") {
                    return None;
                }
                let color = match cv(el, "Color").unwrap_or("0") {
                    "0" => LightColor::Green,
                    "1" => LightColor::Orange,
                    "2" => LightColor::Red,
                    _ => return None,
                };
                let f = self.flag(xs, s, el, "Pulse");
                self.with_flags(vec![f], |v| {
                    vec![st(StmtKind::Light {
                        color: Some(color),
                        pulse: v[0],
                    })]
                })
            }
            "LedOff.vix" => Some(vec![st(StmtKind::Light {
                color: None,
                pulse: false,
            })]),
            "TimerReset.vix" => {
                if self.wired(xs, el, "Timer") {
                    return None;
                }
                let tm = cv(el, "Timer")
                    .and_then(parse_num)
                    .filter(|v| (1.0..=8.0).contains(v))?;
                Some(vec![st(StmtKind::TimerReset { timer: tm as u8 })])
            }
            "GyroReset.vix" => {
                let p = sensor_port(cv(el, "Port")?)?;
                Some(vec![st(StmtKind::GyroReset { port: p })])
            }
            "StopBlock.vix" => Some(vec![st(StmtKind::Stop)]),
            "ToggleInterrupt.vix" => {
                let name = cv(el, "InterruptName")?;
                if self.loops.last().map(|s| s.as_str()) == Some(name) {
                    Some(vec![st(StmtKind::Break)])
                } else {
                    self.warn(format!("ev3g.interrupt: Loop Interrupt of loop {name} (not the innermost loop) kept as a block"));
                    None
                }
            }
            _ => None,
        }
    }

    fn hoist(&mut self, name: &str, lit: Literal) {
        self.hoisted.insert(name.to_string());
        if let Some(v) = self.vars.iter_mut().find(|v| v.name == name) {
            v.init = lit;
        }
    }
}

fn clear_then(clear: bool, cmd: ScreenCmd) -> Stmts {
    let mut v = vec![];
    if clear {
        v.push(st(StmtKind::Screen(ScreenCmd::Clear)));
    }
    v.push(st(StmtKind::Screen(cmd)));
    v
}

fn default(want: Want) -> Expr {
    match want {
        Want::Num => num(0.0),
        Want::Bool => ex(ExprKind::Bool(false)),
        Want::Text => ex(ExprKind::Text(String::new())),
    }
}

fn scope_of(types: &HashMap<String, Type>) -> ev3_ir::Scope<'_> {
    ev3_ir::Scope {
        globals: types.iter().map(|(k, v)| (k.as_str(), *v)).collect(),
        params: HashMap::new(),
    }
}

fn is_bool_expr(e: &Expr, types: &HashMap<String, Type>) -> bool {
    infer(e, &scope_of(types)) == Some(Type::Bool)
}

fn is_text_expr(e: &Expr, types: &HashMap<String, Type>) -> bool {
    infer(e, &scope_of(types)) == Some(Type::Text)
}

/// `(P+Q+abs(P-Q))/2` → max, `(P+Q-abs(P-Q))/2` → min.
fn min_max(e: &Eq) -> Option<(MathFunc, &Eq, &Eq)> {
    let Eq::Bin(EqOp::Div, top, two) = e else {
        return None;
    };
    if **two != Eq::Num(2.0) {
        return None;
    }
    let Eq::Bin(op, sum, abs) = &**top else {
        return None;
    };
    let f = match op {
        EqOp::Add => MathFunc::Max,
        EqOp::Sub => MathFunc::Min,
        _ => return None,
    };
    let Eq::Bin(EqOp::Add, p, q) = &**sum else {
        return None;
    };
    let Eq::Func("abs", d) = &**abs else {
        return None;
    };
    let Eq::Bin(EqOp::Sub, p2, q2) = &**d else {
        return None;
    };
    (p == p2 && q == q2).then_some((f, &**p, &**q))
}

fn eq_to_expr(e: &Eq, ins: &[Expr]) -> Expr {
    if let Some((f, p, q)) = min_max(e) {
        return func(f, vec![eq_to_expr(p, ins), eq_to_expr(q, ins)]);
    }
    match e {
        Eq::Num(v) => num(*v),
        Eq::Input(i) => ins[*i].clone(),
        Eq::Neg(a) => ex(ExprKind::Unary {
            op: UnOp::Neg,
            arg: Box::new(eq_to_expr(a, ins)),
        }),
        Eq::Bin(op, l, r) => {
            let op = match op {
                EqOp::Add => BinOp::Add,
                EqOp::Sub => BinOp::Sub,
                EqOp::Mul => BinOp::Mul,
                EqOp::Div => BinOp::Div,
                EqOp::Mod => BinOp::Mod,
                EqOp::Pow => BinOp::Pow,
            };
            bin(op, eq_to_expr(l, ins), eq_to_expr(r, ins))
        }
        Eq::Func(name, a) => {
            let f = match *name {
                "floor" => MathFunc::Floor,
                "ceil" => MathFunc::Ceil,
                "round" => MathFunc::Round,
                "abs" => MathFunc::Abs,
                "log" => MathFunc::Log,
                "ln" => MathFunc::Ln,
                "sin" => MathFunc::Sin,
                "cos" => MathFunc::Cos,
                "tan" => MathFunc::Tan,
                "asin" => MathFunc::Asin,
                "acos" => MathFunc::Acos,
                "atan" => MathFunc::Atan,
                _ => MathFunc::Sqrt,
            };
            func(f, vec![eq_to_expr(a, ins)])
        }
    }
}

fn bounds_yx(n: XNode) -> (i64, i64) {
    let v: Vec<i64> = n
        .attribute("Bounds")
        .unwrap_or("")
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    (
        v.get(1).copied().unwrap_or(0),
        v.first().copied().unwrap_or(0),
    )
}

/// Imports one program (`.ev3p` text). `variables` = (name, X3 type) declared in
/// Project.lvprojx (`X3Numeric`, `X3Boolean`, `X3String`, `X3NumericArray`).
pub fn import_ev3p(xml: &str, variables: &[(String, String)]) -> Result<Import, ImportError> {
    let src = strip_bom(xml);
    let doc = roxmltree::Document::parse(src).map_err(|e| ImportError::Xml(e.to_string()))?;
    let bd = doc
        .descendants()
        .find(|n| n.has_tag_name("BlockDiagram"))
        .ok_or_else(|| ImportError::Xml("no BlockDiagram".into()))?;
    let mut imp = Imp {
        src,
        vars: vec![],
        types: HashMap::new(),
        warnings: vec![],
        temps: 0,
        loops: vec![],
        leading: false,
        hoisted: HashSet::new(),
        medium: HashSet::new(),
    };
    for (name, ty) in variables {
        let t = match ty.as_str() {
            "X3Numeric" => Type::Number,
            "X3Boolean" => Type::Bool,
            "X3String" => Type::Text,
            "X3NumericArray" => Type::NumberArray,
            _ => {
                imp.warn(format!(
                    "ev3g.var_type: variable `{name}` of type {ty} is not supported"
                ));
                continue;
            }
        };
        if !imp.types.contains_key(name) {
            imp.declare(name, t);
        }
    }
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let Some(t) = n.attribute("Target") {
            if unescape(t).starts_with("MediumMotor") {
                if let Some(p) = cv(n, "MotorPort").and_then(motor_port) {
                    imp.medium.insert(p);
                }
            }
        }
    }
    let xs = XScope::new(bd);
    let mut starts: Vec<(String, XNode)> = xs
        .nodes
        .iter()
        .filter(|(_, n)| n.tag_name().name() == "StartBlock")
        .map(|(k, n)| (k.clone(), *n))
        .collect();
    starts.sort_by_key(|(_, n)| bounds_yx(*n));
    let mut threads = vec![];
    let mut reached: HashSet<String> = HashSet::new();
    for (k, (id, _)) in starts.iter().enumerate() {
        let chain = xs.chain(id, None);
        reached.extend(chain.iter().cloned());
        let mut s = St::new(chain.clone());
        imp.leading = k == 0;
        imp.chain(&xs, &mut s, &chain);
        threads.push(Thread {
            id: BlockId(0),
            span: Span::default(),
            body: s.out,
            comments: vec![],
        });
    }
    if threads.is_empty() {
        imp.warn("ev3g.no_start: the program has no Start block".into());
        threads.push(Thread::default());
    }
    let unconnected = xs
        .nodes
        .iter()
        .filter(|(id, n)| {
            !reached.contains(*id)
                && !matches!(
                    n.tag_name().name(),
                    "StartBlock" | "ConfigurableFlatCaseStructure"
                )
                && n.attribute("Target").is_some()
        })
        .count();
    if unconnected > 0 {
        imp.warn(format!(
            "ev3g.unconnected: {unconnected} block(s) not connected to a Start block were skipped"
        ));
    }
    let mut program = Program {
        images: vec![],
        name: "Program".into(),
        vars: imp.vars,
        functions: vec![],
        threads,
        trailing_comments: vec![],
    };
    program.renumber();
    let mut warnings = imp.warnings;
    for d in ev3_ir::check(&program).iter().filter(|d| d.is_error()) {
        warnings.push(format!("ev3g.check: {}", d.render(Lang::En)));
    }
    Ok(Import { program, warnings })
}

/// Imports the first program of an `.ev3` project.
pub fn import_ev3(bytes: &[u8]) -> Result<Import, ImportError> {
    let files = crate::project::read_zip(bytes).map_err(ImportError::Zip)?;
    let proj = files
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("Project.lvprojx"))
        .map(|(_, d)| String::from_utf8_lossy(d).to_string());
    let (vars, referenced) = match &proj {
        Some(p) => (
            crate::project::declared_variables(p).map_err(ImportError::Xml)?,
            crate::project::referenced_programs(p).unwrap_or_default(),
        ),
        None => (vec![], vec![]),
    };
    let programs: Vec<&(String, Vec<u8>)> = files
        .iter()
        .filter(|(n, _)| n.to_ascii_lowercase().ends_with(".ev3p"))
        .collect();
    let chosen = referenced
        .iter()
        .find_map(|r| programs.iter().find(|(n, _)| n == r))
        .or_else(|| programs.first())
        .ok_or(ImportError::NoProgram)?;
    let text = String::from_utf8_lossy(&chosen.1).to_string();
    let mut imp = import_ev3p(&text, &vars)?;
    if proj.is_none() {
        imp.warnings.push(
            "ev3g.no_project: Project.lvprojx missing; variable types guessed from the blocks"
                .into(),
        );
    }
    if programs.len() > 1 {
        imp.warnings.push(format!(
            "ev3g.more_programs: only {} was imported ({} programs in the project)",
            chosen.0,
            programs.len()
        ));
    }
    let stem = chosen
        .0
        .rsplit_once('.')
        .map(|(a, _)| a)
        .unwrap_or(&chosen.0);
    imp.program.name = stem.to_string();
    Ok(imp)
}
