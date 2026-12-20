//! IR → EV3-G block diagram.

use crate::diagram::{
    CaseItem, Ids, Item, LoopItem, Node, RawItem, Ref, Role, Scope, SwitchItem, Tag, Thread,
};
use crate::equation::{self, fmt_num, Eq, EqOp, INPUT_TERMS};
use crate::recipes::MATH;
use crate::{ExportError, ExportOptions};
use ev3_ir::visit::{stmt_exprs, walk_expr, walk_stmts};
use ev3_ir::*;
use std::collections::{HashMap, HashSet};

/// A value for a block input: a configured constant or a data wire from an output.
#[derive(Clone, Debug)]
pub(crate) enum Src {
    Const(String),
    Wire(Ref, &'static str),
}

/// A scope being filled plus its cache of variable reads (read each variable once per
/// scope and fan the wire out).
struct Sc {
    scope: Scope,
    cache: HashMap<String, (Ref, &'static str)>,
    /// `screen.clear()` merged into the next Display block (`Clear Screen` = True).
    pending_clear: bool,
}

impl Sc {
    fn new() -> Sc {
        Sc {
            scope: Scope::default(),
            cache: HashMap::new(),
            pending_clear: false,
        }
    }
    fn loop_scope(index: Node, stop: Node) -> Sc {
        let mut s = Sc::new();
        s.scope.index = Some(index);
        s.scope.stop = Some(stop);
        s
    }
}

pub(crate) fn port_motor(p: MotorPort) -> String {
    format!("1.{}", p.letter())
}
pub(crate) fn port_sensor(p: u8) -> String {
    format!("1.{p}")
}
fn b(v: bool) -> &'static str {
    if v {
        "True"
    } else {
        "False"
    }
}

pub(crate) fn button_id(bt: Button) -> Option<u8> {
    match bt {
        Button::Left => Some(1),
        Button::Center => Some(2),
        Button::Right => Some(3),
        Button::Up => Some(4),
        Button::Down => Some(5),
        Button::Back | Button::Any => None,
    }
}

/// Comparison enum of the sensor Compare blocks.
pub(crate) fn comparison_code(op: BinOp) -> Option<u8> {
    Some(match op {
        BinOp::Eq => 0,
        BinOp::Ne => 1,
        BinOp::Gt => 2,
        BinOp::Ge => 3,
        BinOp::Lt => 4,
        BinOp::Le => 5,
        _ => return None,
    })
}

/// A sensor condition that maps onto one sensor Compare block (usable as wait, switch
/// selector and loop stop): target + configured terminals.
pub(crate) fn sensor_form(e: &Expr) -> Option<(&'static str, Vec<(&'static str, String)>)> {
    match &e.kind {
        ExprKind::Sensor(SensorRead::Touch(p)) => Some((
            "TouchCompare\\.vix",
            vec![
                ("Port", port_sensor(*p)),
                ("Pressed\\,\\ Released\\ or\\ Bumped", "1".into()),
            ],
        )),
        ExprKind::Sensor(SensorRead::Button(bt)) => Some((
            "ButtonCompare\\.vix",
            vec![("Buttons", buttons_value(*bt)?), ("Action", "1".into())],
        )),
        ExprKind::Unary { op: UnOp::Not, arg } => match &arg.kind {
            ExprKind::Sensor(SensorRead::Touch(p)) => Some((
                "TouchCompare\\.vix",
                vec![
                    ("Port", port_sensor(*p)),
                    ("Pressed\\,\\ Released\\ or\\ Bumped", "0".into()),
                ],
            )),
            ExprKind::Sensor(SensorRead::Button(bt)) => Some((
                "ButtonCompare\\.vix",
                vec![("Buttons", buttons_value(*bt)?), ("Action", "0".into())],
            )),
            _ => None,
        },
        ExprKind::Binary { op, lhs, rhs } => {
            let ExprKind::Sensor(s) = &lhs.kind else {
                return None;
            };
            let ExprKind::Number(k) = rhs.kind else {
                return None;
            };
            let cmp = comparison_code(*op)?.to_string();
            let th = fmt_num(k);
            let std = |t: &'static str, port: String| {
                Some((
                    t,
                    vec![
                        ("Port", port),
                        ("Comparison", cmp.clone()),
                        ("Threshold", th.clone()),
                    ],
                ))
            };
            match *s {
                SensorRead::Color(p, ColorMode::Color) => {
                    if *op == BinOp::Eq && k == k.trunc() && (0.0..=7.0).contains(&k) {
                        Some((
                            "ColorCompare\\.vix",
                            vec![
                                ("Port", port_sensor(p)),
                                ("Set\\ of\\ colors", format!("[{}]", fmt_num(k))),
                            ],
                        ))
                    } else {
                        None
                    }
                }
                SensorRead::Color(p, ColorMode::Reflected) => {
                    std("ColorReflectedIntensityCompare\\.vix", port_sensor(p))
                }
                SensorRead::Color(p, ColorMode::Ambient) => {
                    std("ColorAmbientIntensityCompare\\.vix", port_sensor(p))
                }
                SensorRead::Ultrasonic(p, UltrasonicMode::Cm) => {
                    std("DistanceCMCompare\\.vix", port_sensor(p))
                }
                SensorRead::Ultrasonic(p, UltrasonicMode::Inches) => {
                    std("DistanceInchesCompare\\.vix", port_sensor(p))
                }
                SensorRead::Gyro(p, GyroMode::Angle) => {
                    std("GyroAngleCompare\\.vix", port_sensor(p))
                }
                SensorRead::Gyro(p, GyroMode::Rate) => std("GyroRateCompare\\.vix", port_sensor(p)),
                SensorRead::InfraredProximity(p) => std("IRProximityCompare\\.vix", port_sensor(p)),
                SensorRead::Timer(t) => Some((
                    "TimerCompare\\.vix",
                    vec![
                        ("Timer", t.to_string()),
                        ("Comparison", cmp),
                        ("Threshold", th),
                    ],
                )),
                SensorRead::Motor(port, r) => {
                    let (t, th_term) = match r {
                        MotorReading::Degrees => {
                            ("RotationDegreesCompare\\.vix", "ThresholdDegrees")
                        }
                        MotorReading::Rotations => {
                            ("RotationRotationsCompare\\.vix", "ThresholdRotations")
                        }
                        MotorReading::Speed => ("MotorSpeedCompare\\.vix", "ThresholdSpeed"),
                    };
                    Some((
                        t,
                        vec![
                            ("MotorPort", port_motor(port)),
                            ("Comparison", cmp),
                            (th_term, th),
                        ],
                    ))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn buttons_value(bt: Button) -> Option<String> {
    match bt {
        Button::Any => Some("[1,2,3,4,5]".into()),
        _ => button_id(bt).map(|i| format!("[{i}]")),
    }
}

/// `not c` with comparisons folded (`not (a < b)` → `a >= b`) and double negation removed.
pub(crate) fn negate(e: &Expr, scope: &ev3_ir::Scope) -> Expr {
    match &e.kind {
        ExprKind::Unary { op: UnOp::Not, arg } => (**arg).clone(),
        ExprKind::Bool(v) => Expr::new(ExprKind::Bool(!v)),
        ExprKind::Binary { op, lhs, rhs } if op.is_comparison() => {
            let numeric = infer(lhs, scope) == Some(Type::Number);
            let inv = match op {
                BinOp::Lt if numeric => Some(BinOp::Ge),
                BinOp::Le if numeric => Some(BinOp::Gt),
                BinOp::Gt if numeric => Some(BinOp::Le),
                BinOp::Ge if numeric => Some(BinOp::Lt),
                BinOp::Eq => Some(BinOp::Ne),
                BinOp::Ne => Some(BinOp::Eq),
                _ => None,
            };
            match inv {
                Some(op) => Expr::new(ExprKind::Binary {
                    op,
                    lhs: lhs.clone(),
                    rhs: rhs.clone(),
                }),
                None => Expr::new(ExprKind::Unary {
                    op: UnOp::Not,
                    arg: Box::new(e.clone()),
                }),
            }
        }
        _ => Expr::new(ExprKind::Unary {
            op: UnOp::Not,
            arg: Box::new(e.clone()),
        }),
    }
}

/// Variables assigned anywhere in `body`.
pub(crate) fn written_vars(body: &[Stmt]) -> HashSet<String> {
    let mut out = HashSet::new();
    walk_stmts(body, &mut |s| match &s.kind {
        StmtKind::Set { var, .. }
        | StmtKind::SetIndex { var, .. }
        | StmtKind::Append { var, .. } => {
            out.insert(var.clone());
        }
        _ => {}
    });
    out
}

/// Variables read anywhere in `body`.
pub(crate) fn read_vars(body: &[Stmt]) -> HashSet<String> {
    let mut out = HashSet::new();
    walk_stmts(body, &mut |s| {
        for e in stmt_exprs(&s.kind) {
            expr_vars(e, &mut out);
        }
    });
    out
}

fn expr_vars(e: &Expr, out: &mut HashSet<String>) {
    walk_expr(e, &mut |x| match &x.kind {
        ExprKind::Var(v) | ExprKind::Index { var: v, .. } | ExprKind::Length { var: v } => {
            out.insert(v.clone());
        }
        _ => {}
    });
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

/// Structural equality ignoring ids and spans.
pub(crate) fn same_expr(a: &Expr, b: &Expr) -> bool {
    use ExprKind::*;
    match (&a.kind, &b.kind) {
        (Number(x), Number(y)) => x == y,
        (Bool(x), Bool(y)) => x == y,
        (Text(x), Text(y)) => x == y,
        (Var(x), Var(y)) => x == y,
        (Index { var: v1, index: i1 }, Index { var: v2, index: i2 }) => {
            v1 == v2 && same_expr(i1, i2)
        }
        (Length { var: v1 }, Length { var: v2 }) => v1 == v2,
        (Unary { op: o1, arg: a1 }, Unary { op: o2, arg: a2 }) => o1 == o2 && same_expr(a1, a2),
        (
            Binary {
                op: o1,
                lhs: l1,
                rhs: r1,
            },
            Binary {
                op: o2,
                lhs: l2,
                rhs: r2,
            },
        ) => o1 == o2 && same_expr(l1, l2) && same_expr(r1, r2),
        (Func { func: f1, args: a1 }, Func { func: f2, args: a2 }) => {
            f1 == f2 && a1.len() == a2.len() && a1.iter().zip(a2).all(|(x, y)| same_expr(x, y))
        }
        (Sensor(x), Sensor(y)) => x == y,
        _ => false,
    }
}

fn eq_func_name(f: MathFunc) -> Option<&'static str> {
    Some(match f {
        MathFunc::Abs => "abs",
        MathFunc::Sqrt => "sqrt",
        MathFunc::Floor => "floor",
        MathFunc::Ceil => "ceil",
        MathFunc::Round => "round",
        MathFunc::Sin => "sin",
        MathFunc::Cos => "cos",
        MathFunc::Tan => "tan",
        MathFunc::Asin => "asin",
        MathFunc::Acos => "acos",
        MathFunc::Atan => "atan",
        MathFunc::Ln => "ln",
        MathFunc::Log => "log",
        MathFunc::Min | MathFunc::Max | MathFunc::Random => return None,
    })
}

/// Math-expressible node? (otherwise it is an atom = a wired input)
fn is_arith(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Number(_) => true,
        ExprKind::Unary { op: UnOp::Neg, .. } => true,
        ExprKind::Binary { op, .. } => {
            matches!(
                op,
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow
            )
        }
        ExprKind::Func { func, args } => {
            (eq_func_name(*func).is_some() && args.len() == 1)
                || (matches!(func, MathFunc::Min | MathFunc::Max) && args.len() == 2)
        }
        _ => false,
    }
}

fn arith_children(e: &Expr) -> Vec<&Expr> {
    if !is_arith(e) {
        return vec![];
    }
    match &e.kind {
        ExprKind::Unary { arg, .. } => vec![arg],
        ExprKind::Binary { lhs, rhs, .. } => vec![lhs, rhs],
        ExprKind::Func { args, .. } => args.iter().collect(),
        _ => vec![],
    }
}

/// Atom collector for one Math block.
struct Atoms<'e> {
    list: Vec<&'e Expr>,
}

impl<'e> Atoms<'e> {
    fn index(&mut self, e: &'e Expr, pre: &HashMap<*const Expr, Src>) -> usize {
        let key = e as *const Expr;
        let found = if pre.contains_key(&key) {
            self.list.iter().position(|x| std::ptr::eq(*x, e))
        } else if is_pure(e) {
            self.list
                .iter()
                .position(|x| !pre.contains_key(&(*x as *const Expr)) && same_expr(x, e))
        } else {
            None
        };
        if let Some(i) = found {
            return i;
        }
        self.list.push(e);
        self.list.len() - 1
    }
}

fn to_eq<'e>(e: &'e Expr, atoms: &mut Atoms<'e>, pre: &HashMap<*const Expr, Src>) -> Eq {
    if pre.contains_key(&(e as *const Expr)) || !is_arith(e) {
        return Eq::Input(atoms.index(e, pre));
    }
    match &e.kind {
        ExprKind::Number(v) => Eq::Num(*v),
        ExprKind::Unary { arg, .. } => Eq::Neg(Box::new(to_eq(arg, atoms, pre))),
        ExprKind::Binary { op, lhs, rhs } => {
            let op = match op {
                BinOp::Add => EqOp::Add,
                BinOp::Sub => EqOp::Sub,
                BinOp::Mul => EqOp::Mul,
                BinOp::Div => EqOp::Div,
                BinOp::Mod => EqOp::Mod,
                _ => EqOp::Pow,
            };
            let l = to_eq(lhs, atoms, pre);
            let r = to_eq(rhs, atoms, pre);
            Eq::bin(op, l, r)
        }
        ExprKind::Func { func, args } => match func {
            MathFunc::Min | MathFunc::Max => {
                // max(a,b) = (a+b+abs(a-b))/2, min(a,b) = (a+b-abs(a-b))/2
                let a = to_eq(&args[0], atoms, pre);
                let bb = to_eq(&args[1], atoms, pre);
                let sum = Eq::bin(EqOp::Add, a.clone(), bb.clone());
                let dif = Eq::Func("abs", Box::new(Eq::bin(EqOp::Sub, a, bb)));
                let op = if *func == MathFunc::Max {
                    EqOp::Add
                } else {
                    EqOp::Sub
                };
                Eq::bin(EqOp::Div, Eq::bin(op, sum, dif), Eq::Num(2.0))
            }
            _ => Eq::Func(
                eq_func_name(*func).unwrap_or("abs"),
                Box::new(to_eq(&args[0], atoms, pre)),
            ),
        },
        _ => Eq::Input(atoms.index(e, pre)),
    }
}

fn count_atoms(e: &Expr, pre: &HashMap<*const Expr, Src>) -> usize {
    let mut a = Atoms { list: vec![] };
    let _ = to_eq(e, &mut a, pre);
    a.list.len()
}

pub(crate) struct Compiler<'a> {
    types: HashMap<String, Type>,
    ir_scope_globals: HashMap<String, Type>,
    opts: &'a ExportOptions,
    pub ids: Ids,
    pub warnings: Vec<String>,
    loops: Vec<String>,
    loop_count: u32,
    shared: HashSet<String>,
    hidden: u32,
    pub extra_vars: Vec<(String, Type)>,
    comments: usize,
    updates: usize,
}

type R<T> = Result<T, ExportError>;

fn unsupported(msg: impl Into<String>) -> ExportError {
    ExportError::Unsupported(msg.into())
}

impl<'a> Compiler<'a> {
    pub fn new(p: &Program, opts: &'a ExportOptions) -> Compiler<'a> {
        let types: HashMap<String, Type> =
            p.vars.iter().map(|v| (v.name.clone(), v.ty())).collect();
        // variables shared between threads are never cached (another thread may change them)
        let mut shared = HashSet::new();
        let per: Vec<(HashSet<String>, HashSet<String>)> = p
            .threads
            .iter()
            .map(|t| (written_vars(&t.body), read_vars(&t.body)))
            .collect();
        for (i, (w, _)) in per.iter().enumerate() {
            for (j, (w2, r2)) in per.iter().enumerate() {
                if i != j {
                    for v in w {
                        if w2.contains(v) || r2.contains(v) {
                            shared.insert(v.clone());
                        }
                    }
                }
            }
        }
        Compiler {
            ir_scope_globals: types.clone(),
            types,
            opts,
            ids: Ids::new(),
            warnings: vec![],
            loops: vec![],
            loop_count: 0,
            shared,
            hidden: 0,
            extra_vars: vec![],
            comments: 0,
            updates: 0,
        }
    }

    fn ir_scope(&self) -> ev3_ir::Scope<'_> {
        ev3_ir::Scope {
            globals: self
                .ir_scope_globals
                .iter()
                .map(|(k, v)| (k.as_str(), *v))
                .collect(),
            params: HashMap::new(),
        }
    }

    fn ty(&self, e: &Expr) -> Type {
        infer(e, &self.ir_scope()).unwrap_or(Type::Number)
    }

    fn node(&mut self, tag: Tag, target: &str) -> Node {
        Node::new(self.ids.node(), tag, Role::Normal, target)
    }

    fn push(&mut self, sc: &mut Sc, n: Node) -> usize {
        sc.scope.push(Item::Block(n))
    }

    fn input(&mut self, sc: &mut Sc, at: Ref, term: &'static str, src: Src) {
        match src {
            Src::Const(v) => sc.scope.node_mut(at).set(term, v),
            Src::Wire(r, t) => sc.scope.connect((r, t), (at, term)),
        }
    }

    /// Adds a block whose inputs come from already compiled sources.
    fn block(
        &mut self,
        sc: &mut Sc,
        tag: Tag,
        target: &str,
        consts: &[(&'static str, String)],
        inputs: Vec<(&'static str, Src)>,
    ) -> usize {
        let mut n = self.node(tag, target);
        for (t, v) in consts {
            n.set(t, v.clone());
        }
        let i = self.push(sc, n);
        for (t, s) in inputs {
            self.input(sc, Ref::Item(i), t, s);
        }
        i
    }

    // ------------------------------------------------------------------ variables
    fn get_var(&mut self, sc: &mut Sc, name: &str) -> R<Src> {
        if !self.shared.contains(name) {
            if let Some((r, t)) = sc.cache.get(name) {
                return Ok(Src::Wire(*r, t));
            }
        }
        let ty = *self
            .types
            .get(name)
            .ok_or_else(|| unsupported(format!("unknown variable `{name}`")))?;
        let target = match ty {
            Type::Number => "X3\\.Lib:GlobalGetSingle",
            Type::Bool => "X3\\.Lib:GlobalGetBoolean",
            Type::Text => "X3\\.Lib:GlobalGetString",
            Type::NumberArray => "X3\\.Lib:GlobalGetNumericArray",
        };
        let i = self.block(
            sc,
            Tag::Method,
            target,
            &[("name", name.to_string())],
            vec![],
        );
        if !self.shared.contains(name) {
            sc.cache
                .insert(name.to_string(), (Ref::Item(i), "valueOut"));
        }
        Ok(Src::Wire(Ref::Item(i), "valueOut"))
    }

    fn set_var(&mut self, sc: &mut Sc, name: &str, src: Src) -> R<()> {
        let ty = *self
            .types
            .get(name)
            .ok_or_else(|| unsupported(format!("unknown variable `{name}`")))?;
        let target = match ty {
            Type::Number => "X3\\.Lib:GlobalSetSingle",
            Type::Bool => "X3\\.Lib:GlobalSetBoolean",
            Type::Text => "X3\\.Lib:GlobalSetString",
            Type::NumberArray => "X3\\.Lib:GlobalSetNumericArray",
        };
        self.block(
            sc,
            Tag::Method,
            target,
            &[("name", name.to_string())],
            vec![("valueIn", src)],
        );
        sc.cache.remove(name);
        Ok(())
    }

    // ------------------------------------------------------------------ expressions
    fn num(&mut self, sc: &mut Sc, e: &Expr) -> R<Src> {
        if let ExprKind::Number(v) = e.kind {
            return Ok(Src::Const(fmt_num(v)));
        }
        let mut pre: HashMap<*const Expr, Src> = HashMap::new();
        self.pack(sc, e, &mut pre)
    }

    /// Compiles a numeric expression into Math Advanced blocks with at most 4 wired inputs.
    fn pack(&mut self, sc: &mut Sc, e: &Expr, pre: &mut HashMap<*const Expr, Src>) -> R<Src> {
        if let Some(s) = pre.get(&(e as *const Expr)) {
            return Ok(s.clone());
        }
        if !is_arith(e) {
            return self.atom(sc, e, pre);
        }
        // split off sub-expressions until at most 4 distinct inputs remain
        while count_atoms(e, pre) > 4 {
            let mut best: Option<(&Expr, usize)> = None;
            let mut stack: Vec<&Expr> = arith_children(e);
            while let Some(x) = stack.pop() {
                if pre.contains_key(&(x as *const Expr)) || !is_arith(x) {
                    continue;
                }
                let n = count_atoms(x, pre);
                if (2..=4).contains(&n) {
                    let better = match best {
                        None => true,
                        Some((_, bn)) => n > bn,
                    };
                    if better {
                        best = Some((x, n));
                    }
                }
                stack.extend(arith_children(x));
            }
            let Some((x, _)) = best else { break };
            let s = self.pack(sc, x, pre)?;
            pre.insert(x as *const Expr, s);
        }
        let mut atoms = Atoms { list: vec![] };
        let eq = to_eq(e, &mut atoms, pre);
        if atoms.list.len() > 4 {
            return Err(unsupported("expression too complex for one Math block"));
        }
        let mut srcs = vec![];
        for a in atoms.list.clone() {
            let s = match pre.get(&(a as *const Expr)) {
                Some(s) => s.clone(),
                None => self.atom(sc, a, pre)?,
            };
            srcs.push(s);
        }
        let text = equation::print(&eq);
        let mut inputs = vec![];
        for (k, s) in srcs.into_iter().enumerate() {
            inputs.push((INPUT_TERMS[k], s));
        }
        let i = self.block(sc, Tag::Method, MATH, &[("Equation", text)], inputs);
        Ok(Src::Wire(Ref::Item(i), "Result"))
    }

    /// A numeric value that is not plain arithmetic: variable, array access, sensor, random.
    fn atom(&mut self, sc: &mut Sc, e: &Expr, pre: &mut HashMap<*const Expr, Src>) -> R<Src> {
        match &e.kind {
            ExprKind::Number(v) => Ok(Src::Const(fmt_num(*v))),
            ExprKind::Var(n) => self.get_var(sc, n),
            ExprKind::Index { var, index } => {
                let arr = self.get_var(sc, var)?;
                let idx = self.pack_or_const(sc, index, pre)?;
                let i = self.block(
                    sc,
                    Tag::Method,
                    "ArrayReadAtIndex\\.vix",
                    &[],
                    vec![("arrayInNumeric", arr), ("Index", idx)],
                );
                Ok(Src::Wire(Ref::Item(i), "valueOut"))
            }
            ExprKind::Length { var } => {
                let arr = self.get_var(sc, var)?;
                let i = self.block(
                    sc,
                    Tag::Method,
                    "ArrayGetSize\\.vix",
                    &[],
                    vec![("arrayInNumeric", arr)],
                );
                Ok(Src::Wire(Ref::Item(i), "Size"))
            }
            ExprKind::Func {
                func: MathFunc::Random,
                args,
            } if args.len() == 2 => {
                let lo = self.pack_or_const(sc, &args[0], pre)?;
                let hi = self.pack_or_const(sc, &args[1], pre)?;
                let i = self.block(
                    sc,
                    Tag::Method,
                    "RandomSingle\\.vix",
                    &[],
                    vec![("Lower", lo), ("Upper", hi)],
                );
                Ok(Src::Wire(Ref::Item(i), "Number"))
            }
            ExprKind::Sensor(s) => self.sensor_value(sc, *s),
            _ if is_arith(e) => self.pack(sc, e, pre),
            _ => Err(unsupported(format!("numeric expression {:?}", e.kind))),
        }
    }

    fn pack_or_const(
        &mut self,
        sc: &mut Sc,
        e: &Expr,
        pre: &mut HashMap<*const Expr, Src>,
    ) -> R<Src> {
        if let ExprKind::Number(v) = e.kind {
            return Ok(Src::Const(fmt_num(v)));
        }
        self.pack(sc, e, pre)
    }

    fn sensor_value(&mut self, sc: &mut Sc, s: SensorRead) -> R<Src> {
        let (target, consts, out): (&str, Vec<(&'static str, String)>, &'static str) = match s {
            SensorRead::Color(p, ColorMode::Color) => {
                ("ColorValue\\.vix", vec![("Port", port_sensor(p))], "Color")
            }
            SensorRead::Color(p, ColorMode::Reflected) => (
                "ColorReflectedIntensity\\.vix",
                vec![("Port", port_sensor(p))],
                "Value",
            ),
            SensorRead::Color(p, ColorMode::Ambient) => (
                "ColorAmbientIntensity\\.vix",
                vec![("Port", port_sensor(p))],
                "Value",
            ),
            SensorRead::Ultrasonic(p, UltrasonicMode::Cm) => (
                "DistanceCM\\.vix",
                vec![("Port", port_sensor(p))],
                "Distance",
            ),
            SensorRead::Ultrasonic(p, UltrasonicMode::Inches) => (
                "DistanceInches\\.vix",
                vec![("Port", port_sensor(p))],
                "DistanceInches",
            ),
            SensorRead::Gyro(p, GyroMode::Angle) => {
                ("GyroDegrees\\.vix", vec![("Port", port_sensor(p))], "Angle")
            }
            SensorRead::Gyro(p, GyroMode::Rate) => {
                ("GyroRate\\.vix", vec![("Port", port_sensor(p))], "Rate")
            }
            SensorRead::InfraredProximity(p) => (
                "IRProximity\\.vix",
                vec![("Port", port_sensor(p))],
                "Proximity",
            ),
            SensorRead::ButtonId => ("ButtonValue\\.vix", vec![], "Value"),
            SensorRead::Timer(t) => (
                "TimerValue\\.vix",
                vec![("Timer", t.to_string())],
                "Timer\\ Value",
            ),
            SensorRead::Motor(port, MotorReading::Degrees) => (
                "RotationValue\\.vix",
                vec![("MotorPort", port_motor(port))],
                "Degrees",
            ),
            SensorRead::Motor(port, MotorReading::Rotations) => (
                "RotationValueRotations\\.vix",
                vec![("MotorPort", port_motor(port))],
                "Rotations",
            ),
            SensorRead::Motor(port, MotorReading::Speed) => (
                "MotorSpeedSensor\\.vix",
                vec![("MotorPort", port_motor(port))],
                "Speed",
            ),
            SensorRead::Touch(_) | SensorRead::Button(_) => return self.boolean_sensor(sc, s),
        };
        let i = self.block(sc, Tag::Method, target, &consts, vec![]);
        Ok(Src::Wire(Ref::Item(i), out))
    }

    fn boolean_sensor(&mut self, sc: &mut Sc, s: SensorRead) -> R<Src> {
        let e = Expr::new(ExprKind::Sensor(s));
        let Some((target, consts)) = sensor_form(&e) else {
            return Err(unsupported(
                "button.back cannot be read in EV3-G (the Back button ends the program)",
            ));
        };
        let i = self.block(sc, Tag::Method, target, &consts, vec![]);
        Ok(Src::Wire(Ref::Item(i), "Result"))
    }

    fn boolean(&mut self, sc: &mut Sc, e: &Expr) -> R<Src> {
        match &e.kind {
            ExprKind::Bool(v) => Ok(Src::Const(b(*v).into())),
            ExprKind::Var(n) => self.get_var(sc, n),
            ExprKind::Sensor(s) => self.boolean_sensor(sc, *s),
            ExprKind::Unary { op: UnOp::Not, arg } => {
                let a = self.boolean(sc, arg)?;
                let i = self.block(sc, Tag::Method, "Boolean_Not\\.vix", &[], vec![("A", a)]);
                Ok(Src::Wire(Ref::Item(i), "Result"))
            }
            ExprKind::Binary {
                op: op @ (BinOp::And | BinOp::Or),
                lhs,
                rhs,
            } => {
                let a = self.boolean(sc, lhs)?;
                let bb = self.boolean(sc, rhs)?;
                let t = if *op == BinOp::And {
                    "Boolean_And\\.vix"
                } else {
                    "Boolean_Or\\.vix"
                };
                let i = self.block(sc, Tag::Method, t, &[], vec![("A", a), ("B", bb)]);
                Ok(Src::Wire(Ref::Item(i), "Result"))
            }
            ExprKind::Binary { op, lhs, rhs } if op.is_comparison() => match self.ty(lhs) {
                Type::Number => {
                    let x = self.num(sc, lhs)?;
                    let y = self.num(sc, rhs)?;
                    let t = match op {
                        BinOp::Eq => "Comparison_Equal\\.vix",
                        BinOp::Ne => "Comparison_NotEqual\\.vix",
                        BinOp::Gt => "Comparison_Greater\\.vix",
                        BinOp::Ge => "Comparison_GreaterEqual\\.vix",
                        BinOp::Lt => "Comparison_Less\\.vix",
                        _ => "Comparison_LessEqual\\.vix",
                    };
                    let i = self.block(sc, Tag::Method, t, &[], vec![("x", x), ("y", y)]);
                    Ok(Src::Wire(Ref::Item(i), "Result"))
                }
                Type::Bool if matches!(op, BinOp::Eq | BinOp::Ne) => {
                    let a = self.boolean(sc, lhs)?;
                    let bb = self.boolean(sc, rhs)?;
                    let i = self.block(
                        sc,
                        Tag::Method,
                        "Boolean_XOr\\.vix",
                        &[],
                        vec![("A", a), ("B", bb)],
                    );
                    if *op == BinOp::Ne {
                        return Ok(Src::Wire(Ref::Item(i), "Result"));
                    }
                    let j = self.block(
                        sc,
                        Tag::Method,
                        "Boolean_Not\\.vix",
                        &[],
                        vec![("A", Src::Wire(Ref::Item(i), "Result"))],
                    );
                    Ok(Src::Wire(Ref::Item(j), "Result"))
                }
                _ => Err(unsupported(
                    "comparing texts is not supported by the EV3-G export",
                )),
            },
            _ => Err(unsupported(format!("logic expression {:?}", e.kind))),
        }
    }

    fn text(&mut self, sc: &mut Sc, e: &Expr) -> R<Src> {
        match self.ty(e) {
            Type::Number => return self.num(sc, e),
            Type::Bool => return self.boolean(sc, e),
            _ => {}
        }
        match &e.kind {
            ExprKind::Text(s) => Ok(Src::Const(s.clone())),
            ExprKind::Var(n) => self.get_var(sc, n),
            ExprKind::Binary { op: BinOp::Add, .. } => {
                // flatten the left spine: ((a + b) + c) + d -> Merge(a, b, c) -> Merge(_, d)
                let mut parts: Vec<&Expr> = vec![];
                let mut cur = e;
                while let ExprKind::Binary {
                    op: BinOp::Add,
                    lhs,
                    rhs,
                } = &cur.kind
                {
                    if self.ty(cur) != Type::Text {
                        break;
                    }
                    parts.push(rhs);
                    cur = lhs;
                }
                parts.push(cur);
                parts.reverse();
                let mut srcs = vec![];
                for p in &parts {
                    srcs.push(self.text(sc, p)?);
                }
                let mut it = srcs.into_iter();
                let mut acc = it.next().unwrap_or(Src::Const(String::new()));
                let rest: Vec<Src> = it.collect();
                for chunk in rest.chunks(2) {
                    let mut inputs = vec![("A", acc.clone()), ("B", chunk[0].clone())];
                    if let Some(c) = chunk.get(1) {
                        inputs.push(("C", c.clone()));
                    }
                    let i = self.block(sc, Tag::Method, "ConcatenateStrings\\.vix", &[], inputs);
                    acc = Src::Wire(Ref::Item(i), "Result");
                }
                Ok(acc)
            }
            _ => Err(unsupported(format!("text expression {:?}", e.kind))),
        }
    }

    // ------------------------------------------------------------------ statements
    pub fn thread(&mut self, body: &[Stmt], inits: &[VarDecl]) -> R<Scope> {
        let mut sc = Sc::new();
        for v in inits {
            let val = match &v.init {
                Literal::Number(x) => fmt_num(*x),
                Literal::Bool(x) => b(*x).into(),
                Literal::Text(s) => s.clone(),
                Literal::NumberArray(xs) => format!(
                    "[{}]",
                    xs.iter().map(|x| fmt_num(*x)).collect::<Vec<_>>().join(",")
                ),
            };
            self.set_var(&mut sc, &v.name, Src::Const(val))?;
        }
        self.body(&mut sc, body)?;
        Ok(sc.scope)
    }

    fn body(&mut self, sc: &mut Sc, body: &[Stmt]) -> R<()> {
        for (k, s) in body.iter().enumerate() {
            if let StmtKind::Screen(ScreenCmd::Clear) = s.kind {
                let next_draws = matches!(
                    body.get(k + 1).map(|n| &n.kind),
                    Some(StmtKind::Screen(
                        ScreenCmd::Text { .. }
                            | ScreenCmd::Line { .. }
                            | ScreenCmd::Rect { .. }
                            | ScreenCmd::Circle { .. }
                            | ScreenCmd::Pixel { .. }
                    ))
                );
                if next_draws {
                    sc.pending_clear = true;
                    continue;
                }
            }
            self.stmt(sc, s)?;
            if matches!(s.kind, StmtKind::Stop) {
                if k + 1 < body.len() {
                    self.warnings.push(format!(
                        "ev3g.dead_code: {} statement(s) after `stop` were not exported (Stop Program has no output)",
                        body.len() - k - 1
                    ));
                }
                break;
            }
        }
        Ok(())
    }

    fn display(
        &mut self,
        sc: &mut Sc,
        target: &str,
        consts: Vec<(&'static str, String)>,
        inputs: Vec<(&'static str, Src)>,
    ) {
        let mut consts = consts;
        consts.push(("Clear\\ Screen", b(sc.pending_clear).into()));
        sc.pending_clear = false;
        self.block(sc, Tag::Method, target, &consts, inputs);
    }

    fn new_loop(&mut self, stop_target: &str) -> (LoopItem, Sc) {
        self.loop_count += 1;
        let name = format!("{:02}", self.loop_count);
        let index = Node::new("n0".into(), Tag::Method, Role::LoopIndex, "LoopIndex\\.vix");
        let stop = Node::new("n1".into(), Tag::Method, Role::Stop, stop_target);
        let l = LoopItem {
            id: self.ids.node(),
            interrupt: name,
            body: Scope::default(),
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            seq_y: 0,
            seq_in: None,
            seq_out: None,
        };
        (l, Sc::loop_scope(index, stop))
    }

    fn finish_loop(&mut self, sc: &mut Sc, mut l: LoopItem, inner: Sc, body: &[Stmt]) {
        l.body = inner.scope;
        sc.scope.push(Item::Loop(Box::new(l)));
        for v in written_vars(body) {
            sc.cache.remove(&v);
        }
    }

    fn stmt(&mut self, sc: &mut Sc, s: &Stmt) -> R<()> {
        match &s.kind {
            StmtKind::Comment(_) => {
                self.comments += 1;
            }
            StmtKind::Set { var, value } => {
                let ty = *self
                    .types
                    .get(var)
                    .ok_or_else(|| unsupported(format!("unknown variable `{var}`")))?;
                let src = match ty {
                    Type::Number => self.num(sc, value)?,
                    Type::Bool => self.boolean(sc, value)?,
                    Type::Text => self.text(sc, value)?,
                    Type::NumberArray => match &value.kind {
                        ExprKind::Var(n) => self.get_var(sc, n)?,
                        _ => return Err(unsupported("array value")),
                    },
                };
                self.set_var(sc, var, src)?;
            }
            StmtKind::SetIndex { var, index, value } => {
                let arr = self.get_var(sc, var)?;
                let idx = self.num(sc, index)?;
                let v = self.num(sc, value)?;
                let i = self.block(
                    sc,
                    Tag::Method,
                    "ArrayWriteAtIndex\\.vix",
                    &[],
                    vec![("arrayInNumeric", arr), ("Index", idx), ("valueIn", v)],
                );
                self.set_var(sc, var, Src::Wire(Ref::Item(i), "arrayOutNumeric"))?;
            }
            StmtKind::Append { var, value } => {
                let arr = self.get_var(sc, var)?;
                let v = self.num(sc, value)?;
                let i = self.block(
                    sc,
                    Tag::Method,
                    "ArrayBuild\\.vix",
                    &[],
                    vec![("arrayInNumeric", arr), ("valueIn", v)],
                );
                self.set_var(sc, var, Src::Wire(Ref::Item(i), "arrayOutNumeric"))?;
            }
            StmtKind::If {
                cond,
                then_body,
                else_body,
            } => {
                if let ExprKind::Binary {
                    op: op @ (BinOp::Eq | BinOp::Ne),
                    lhs,
                    rhs,
                } = &cond.kind
                {
                    if let (Type::Text, ExprKind::Text(lit)) = (self.ty(lhs), &rhs.kind) {
                        // text switch: case "lit" and a default case
                        let src = self.text(sc, lhs)?;
                        let (hit, other) = if *op == BinOp::Eq {
                            (then_body, else_body)
                        } else {
                            (else_body, then_body)
                        };
                        let other_pat = if lit.is_empty() { "\" \"" } else { "\"\"" };
                        let mut cases = vec![];
                        for (pat, body) in
                            [(format!("\"{lit}\""), hit), (other_pat.to_string(), other)]
                        {
                            let mut inner = Sc::new();
                            self.body(&mut inner, body)?;
                            cases.push(CaseItem {
                                id: self.ids.case(),
                                pattern: pat,
                                body: inner.scope,
                            });
                        }
                        let sw = SwitchItem {
                            id: self.ids.node(),
                            selector: Node::new(
                                self.ids.node(),
                                Tag::Paired,
                                Role::Selector,
                                "CaseSelector_String\\.vix",
                            ),
                            data_type: "String",
                            cases,
                            default: 1,
                            x: 0,
                            case_w: 0,
                            case_h: vec![],
                            seq_out: None,
                        };
                        let i = sc.scope.push(Item::Switch(Box::new(sw)));
                        self.input(sc, Ref::Item(i), "String", src);
                        for v in written_vars(then_body)
                            .into_iter()
                            .chain(written_vars(else_body))
                        {
                            sc.cache.remove(&v);
                        }
                        return Ok(());
                    }
                }
                let form = if self.opts.sensor_compare_modes {
                    sensor_form(cond)
                } else {
                    None
                };
                let (selector, src) = match form {
                    Some((target, consts)) => {
                        let mut n = Node::new(self.ids.node(), Tag::Paired, Role::Selector, target);
                        for (t, v) in consts {
                            n.set(t, v);
                        }
                        (n, None)
                    }
                    None => {
                        let src = self.boolean(sc, cond)?;
                        (
                            Node::new(
                                self.ids.node(),
                                Tag::Paired,
                                Role::Selector,
                                "CaseSelector_Boolean\\.vix",
                            ),
                            Some(src),
                        )
                    }
                };
                let mut cases = vec![];
                for (pat, body) in [("True", then_body), ("False", else_body)] {
                    let mut inner = Sc::new();
                    self.body(&mut inner, body)?;
                    cases.push(CaseItem {
                        id: self.ids.case(),
                        pattern: pat.into(),
                        body: inner.scope,
                    });
                }
                let sw = SwitchItem {
                    id: self.ids.node(),
                    selector,
                    data_type: "Boolean",
                    cases,
                    default: 0,
                    x: 0,
                    case_w: 0,
                    case_h: vec![],
                    seq_out: None,
                };
                let i = sc.scope.push(Item::Switch(Box::new(sw)));
                if let Some(src) = src {
                    self.input(sc, Ref::Item(i), "Boolean", src);
                }
                for v in written_vars(then_body)
                    .into_iter()
                    .chain(written_vars(else_body))
                {
                    sc.cache.remove(&v);
                }
            }
            StmtKind::Forever { body } => {
                let trailing = match body.last().map(|s| &s.kind) {
                    Some(StmtKind::If {
                        cond,
                        then_body,
                        else_body,
                    }) if else_body.is_empty()
                        && then_body.len() == 1
                        && matches!(then_body[0].kind, StmtKind::Break) =>
                    {
                        Some(cond)
                    }
                    _ => None,
                };
                match trailing {
                    Some(cond) => {
                        let form = if self.opts.sensor_compare_modes {
                            sensor_form(cond)
                        } else {
                            None
                        };
                        let target = form.as_ref().map(|f| f.0).unwrap_or("StopIfTrue\\.vix");
                        let (l, mut inner) = self.new_loop(target);
                        self.loops.push(l.interrupt.clone());
                        self.body(&mut inner, &body[..body.len() - 1])?;
                        match form {
                            Some((_, consts)) => {
                                let stop = inner.scope.stop.as_mut().expect("stop");
                                for (t, v) in consts {
                                    stop.set(t, v);
                                }
                            }
                            None => {
                                let src = self.boolean(&mut inner, cond)?;
                                self.input(&mut inner, Ref::Stop, "Do\\ Stop", src);
                            }
                        }
                        self.loops.pop();
                        self.finish_loop(sc, l, inner, body);
                    }
                    None => {
                        let (l, mut inner) = self.new_loop("StopNever\\.vix");
                        self.loops.push(l.interrupt.clone());
                        self.body(&mut inner, body)?;
                        self.loops.pop();
                        self.finish_loop(sc, l, inner, body);
                    }
                }
            }
            StmtKind::While { cond, body } | StmtKind::RepeatUntil { cond, body } => {
                // pre-checked loop: loop { s = <stop condition>; switch s { False: body } } until s
                let stop_cond = match &s.kind {
                    StmtKind::While { .. } => negate(cond, &self.ir_scope()),
                    _ => cond.clone(),
                };
                let (l, mut inner) = self.new_loop("StopIfTrue\\.vix");
                self.loops.push(l.interrupt.clone());
                let src = self.boolean(&mut inner, &stop_cond)?;
                let mut cases = vec![];
                for (pat, b) in [("True", &[][..]), ("False", &body[..])] {
                    let mut c = Sc::new();
                    self.body(&mut c, b)?;
                    cases.push(CaseItem {
                        id: self.ids.case(),
                        pattern: pat.into(),
                        body: c.scope,
                    });
                }
                let sw = SwitchItem {
                    id: self.ids.node(),
                    selector: Node::new(
                        self.ids.node(),
                        Tag::Paired,
                        Role::Selector,
                        "CaseSelector_Boolean\\.vix",
                    ),
                    data_type: "Boolean",
                    cases,
                    default: 0,
                    x: 0,
                    case_w: 0,
                    case_h: vec![],
                    seq_out: None,
                };
                let i = inner.scope.push(Item::Switch(Box::new(sw)));
                self.input(&mut inner, Ref::Item(i), "Boolean", src.clone());
                self.input(&mut inner, Ref::Stop, "Do\\ Stop", src);
                self.loops.pop();
                self.finish_loop(sc, l, inner, body);
            }
            StmtKind::Repeat { count, body } => {
                if let Some(c) = count
                    .as_number()
                    .filter(|_| matches!(count.kind, ExprKind::Number(_)))
                {
                    let n = c.round();
                    if n != c {
                        self.warnings.push(format!(
                            "ev3g.repeat_rounded: repeat count {} rounded to {}",
                            fmt_num(c),
                            fmt_num(n)
                        ));
                    }
                    if n < 1.0 {
                        self.warnings.push("ev3g.repeat_zero: `repeat` with a count below 1 was not exported (never runs)".into());
                        return Ok(());
                    }
                    let (l, mut inner) = self.new_loop("StopAfterNumberIterations\\.vix");
                    inner
                        .scope
                        .stop
                        .as_mut()
                        .expect("stop")
                        .set("Iterations\\ To\\ Run", fmt_num(n));
                    self.loops.push(l.interrupt.clone());
                    self.body(&mut inner, body)?;
                    self.loops.pop();
                    self.finish_loop(sc, l, inner, body);
                } else {
                    self.warnings.push(
                        "ev3g.repeat_count: EV3-G count loops run at least once; a computed count below 1 behaves differently"
                            .into(),
                    );
                    let mut deps = HashSet::new();
                    expr_vars(count, &mut deps);
                    let written = written_vars(body);
                    let stable = is_pure(count) && deps.iter().all(|d| !written.contains(d));
                    let hidden = if stable {
                        None
                    } else {
                        self.hidden += 1;
                        let name = format!("_repeat{}", self.hidden);
                        self.types.insert(name.clone(), Type::Number);
                        self.ir_scope_globals.insert(name.clone(), Type::Number);
                        self.extra_vars.push((name.clone(), Type::Number));
                        let src = self.num(sc, count)?;
                        self.set_var(sc, &name, src)?;
                        Some(name)
                    };
                    let (l, mut inner) = self.new_loop("StopAfterNumberIterations\\.vix");
                    self.loops.push(l.interrupt.clone());
                    self.body(&mut inner, body)?;
                    let src = match &hidden {
                        Some(h) => self.get_var(&mut inner, h)?,
                        None => self.num(&mut inner, count)?,
                    };
                    self.input(&mut inner, Ref::Stop, "Iterations\\ To\\ Run", src);
                    self.loops.pop();
                    self.finish_loop(sc, l, inner, body);
                }
            }
            StmtKind::Break => {
                let name = self
                    .loops
                    .last()
                    .cloned()
                    .ok_or_else(|| unsupported("break outside a loop"))?;
                self.block(
                    sc,
                    Tag::Method,
                    "ToggleInterrupt\\.vix",
                    &[("InterruptName", name)],
                    vec![],
                );
            }
            StmtKind::Wait(Wait::Seconds(e)) => {
                let src = self.num(sc, e)?;
                self.block(
                    sc,
                    Tag::Wait,
                    "TimeCompare\\.vix",
                    &[],
                    vec![("How\\ Long", src)],
                );
            }
            StmtKind::Wait(Wait::Until(cond)) => {
                let form = if self.opts.sensor_compare_modes {
                    sensor_form(cond)
                } else {
                    None
                };
                match form {
                    Some((target, consts)) => {
                        self.block(sc, Tag::Wait, target, &consts, vec![]);
                    }
                    None => {
                        // polling loop: do { c = cond } until c
                        let (l, mut inner) = self.new_loop("StopIfTrue\\.vix");
                        let src = self.boolean(&mut inner, cond)?;
                        self.input(&mut inner, Ref::Stop, "Do\\ Stop", src);
                        self.finish_loop(sc, l, inner, &[]);
                    }
                }
            }
            StmtKind::Motor(m) => self.motor(sc, m)?,
            StmtKind::Move(m) => self.move_cmd(sc, m)?,
            StmtKind::Screen(c) => self.screen(sc, c)?,
            StmtKind::Sound(SoundCmd::Tone {
                freq,
                seconds,
                volume,
                wait,
            }) => {
                let f = self.num(sc, freq)?;
                let d = self.num(sc, seconds)?;
                let v = self.num(sc, volume)?;
                let pt = if *wait { "0" } else { "1" };
                self.block(
                    sc,
                    Tag::Method,
                    "PlayTone\\.vix",
                    &[("Play\\ Type", pt.into())],
                    vec![("Frequency", f), ("Duration", d), ("Volume", v)],
                );
            }
            StmtKind::Sound(SoundCmd::Stop) => {
                self.block(sc, Tag::Method, "PlaySoundStop\\.vix", &[], vec![]);
            }
            StmtKind::Light { color, pulse } => match color {
                Some(c) => {
                    let code = match c {
                        LightColor::Green => "0",
                        LightColor::Orange => "1",
                        LightColor::Red => "2",
                    };
                    self.block(
                        sc,
                        Tag::Method,
                        "LedOn\\.vix",
                        &[("Color", code.into()), ("Pulse", b(*pulse).into())],
                        vec![],
                    );
                }
                None => {
                    self.block(sc, Tag::Method, "LedOff\\.vix", &[], vec![]);
                }
            },
            StmtKind::TimerReset { timer } => {
                self.block(
                    sc,
                    Tag::Method,
                    "TimerReset\\.vix",
                    &[("Timer", timer.to_string())],
                    vec![],
                );
            }
            StmtKind::GyroReset { port } => {
                self.block(
                    sc,
                    Tag::Method,
                    "GyroReset\\.vix",
                    &[("Port", port_sensor(*port))],
                    vec![],
                );
            }
            StmtKind::Call { name, .. } => {
                return Err(unsupported(format!("call of `{name}` was not inlined")))
            }
            StmtKind::Stop => {
                self.block(sc, Tag::Method, "StopBlock\\.vix", &[], vec![]);
            }
            StmtKind::Unsupported { target, xml } => match RawItem::from_xml(xml, &mut self.ids) {
                Some(r) => {
                    sc.scope.push(Item::Raw(Box::new(r)));
                    sc.cache.clear();
                }
                None => self.warnings.push(format!(
                    "ev3g.unsupported_dropped: preserved block {target} could not be re-emitted"
                )),
            },
        }
        Ok(())
    }

    fn motor(&mut self, sc: &mut Sc, m: &MotorCmd) -> R<()> {
        let port = port_motor(m.port);
        let medium = m.kind == MotorKind::Medium;
        let pick = |large: &'static str, med: &'static str| if medium { med } else { large };
        match &m.action {
            MotorAction::On { power } => {
                let p = self.num(sc, power)?;
                let t = pick("MotorUnlimited\\.vix", "MediumMotorUnlimited\\.vix");
                self.block(
                    sc,
                    Tag::Method,
                    t,
                    &[("MotorPort", port)],
                    vec![("Speed", p)],
                );
            }
            MotorAction::Raw { power } => {
                let p = self.num(sc, power)?;
                self.block(
                    sc,
                    Tag::Method,
                    "RawMotorOn\\.vix",
                    &[("MotorPort", port)],
                    vec![("Power", p)],
                );
            }
            MotorAction::OnFor {
                power,
                amount,
                unit,
                brake,
            } => {
                let p = self.num(sc, power)?;
                let a = self.num(sc, amount)?;
                let (t, term) = match unit {
                    Unit::Degrees => (
                        pick("MotorDistance\\.vix", "MediumMotorDistance\\.vix"),
                        "Degrees",
                    ),
                    Unit::Rotations => (
                        pick(
                            "MotorDistanceRotations\\.vix",
                            "MediumMotorDistanceRotations\\.vix",
                        ),
                        "Rotations",
                    ),
                    Unit::Seconds => (pick("MotorTime\\.vix", "MediumMotorTime\\.vix"), "Seconds"),
                };
                self.block(
                    sc,
                    Tag::Method,
                    t,
                    &[("MotorPort", port), ("Brake\\ At\\ End", b(*brake).into())],
                    vec![("Speed", p), (term, a)],
                );
            }
            MotorAction::Off { brake } => {
                let t = pick("MotorStop\\.vix", "MediumMotorStop\\.vix");
                self.block(
                    sc,
                    Tag::Method,
                    t,
                    &[("MotorPort", port), ("Brake\\ At\\ End", b(*brake).into())],
                    vec![],
                );
            }
            MotorAction::ResetRotation => {
                self.block(
                    sc,
                    Tag::Method,
                    "RotationReset\\.vix",
                    &[("MotorPort", port)],
                    vec![],
                );
            }
        }
        Ok(())
    }

    fn move_cmd(&mut self, sc: &mut Sc, m: &MoveCmd) -> R<()> {
        // EV3-G port pairs are written in ascending order (A+B ... C+D)
        let swapped = m.left > m.right;
        let (l, r) = if swapped {
            (m.right, m.left)
        } else {
            (m.left, m.right)
        };
        if swapped {
            self.warnings.push(format!(
                "ev3g.move_ports_swapped: {}{} written as {}+{} (speeds/steering adjusted)",
                m.left.letter(),
                m.right.letter(),
                l.letter(),
                r.letter()
            ));
        }
        let ports = format!("1.{}+{}", l.letter(), r.letter());
        let fix = |a: &Expr, bb: &Expr| -> (Expr, Expr) {
            if !swapped {
                return (a.clone(), bb.clone());
            }
            match m.style {
                MoveStyle::Tank => (bb.clone(), a.clone()),
                MoveStyle::Steer => {
                    let neg = match a.kind {
                        ExprKind::Number(v) => Expr::num(-v),
                        _ => Expr::new(ExprKind::Unary {
                            op: UnOp::Neg,
                            arg: Box::new(a.clone()),
                        }),
                    };
                    (neg, bb.clone())
                }
            }
        };
        let (ta, tb) = match m.style {
            MoveStyle::Tank => ("Speed\\ Left", "Speed\\ Right"),
            MoveStyle::Steer => ("Steering", "Speed"),
        };
        let tank = m.style == MoveStyle::Tank;
        match &m.action {
            MoveAction::On { a, b: bb } => {
                let (a, bb) = fix(a, bb);
                let sa = self.num(sc, &a)?;
                let sb = self.num(sc, &bb)?;
                let t = if tank {
                    "MoveTankMode\\.vix"
                } else {
                    "MoveUnlimited\\.vix"
                };
                self.block(
                    sc,
                    Tag::Method,
                    t,
                    &[("Ports", ports)],
                    vec![(ta, sa), (tb, sb)],
                );
            }
            MoveAction::OnFor {
                a,
                b: bb,
                amount,
                unit,
                brake,
            } => {
                let (a, bb) = fix(a, bb);
                let sa = self.num(sc, &a)?;
                let sb = self.num(sc, &bb)?;
                let am = self.num(sc, amount)?;
                let (t, term) = match (unit, tank) {
                    (Unit::Degrees, true) => ("MoveTankDistance\\.vix", "Degrees"),
                    (Unit::Rotations, true) => ("MoveTankDistanceRotations\\.vix", "Rotations"),
                    (Unit::Seconds, true) => ("MoveTankTime\\.vix", "Seconds"),
                    (Unit::Degrees, false) => ("MoveDistance\\.vix", "Degrees"),
                    (Unit::Rotations, false) => ("MoveDistanceRotations\\.vix", "Rotations"),
                    (Unit::Seconds, false) => ("MoveTime\\.vix", "Seconds"),
                };
                self.block(
                    sc,
                    Tag::Method,
                    t,
                    &[("Ports", ports), ("Brake\\ At\\ End", b(*brake).into())],
                    vec![(ta, sa), (tb, sb), (term, am)],
                );
            }
            MoveAction::Off { brake } => {
                let t = if tank {
                    "MoveTankStop\\.vix"
                } else {
                    "MoveStop\\.vix"
                };
                self.block(
                    sc,
                    Tag::Method,
                    t,
                    &[("Ports", ports), ("Brake\\ At\\ End", b(*brake).into())],
                    vec![],
                );
            }
        }
        Ok(())
    }

    fn screen(&mut self, sc: &mut Sc, c: &ScreenCmd) -> R<()> {
        match c {
            ScreenCmd::Clear => {
                // a blank screen: clear + one pixel in background colour
                sc.pending_clear = true;
                self.display(
                    sc,
                    "DisplayPoint\\.vix",
                    vec![
                        ("X", "0".into()),
                        ("Y", "0".into()),
                        ("Invert\\ Color", "True".into()),
                    ],
                    vec![],
                );
            }
            ScreenCmd::Update => {
                self.updates += 1;
            }
            ScreenCmd::Text {
                value,
                x,
                y,
                font,
                invert,
            } => {
                let v = match (&value.kind, self.ty(value)) {
                    (ExprKind::Number(n), _) => Src::Const(fmt_num(*n)),
                    (_, Type::Text) => self.text(sc, value)?,
                    (_, Type::Bool) => self.boolean(sc, value)?,
                    _ => self.num(sc, value)?,
                };
                let sx = self.num(sc, x)?;
                let sy = self.num(sc, y)?;
                self.display(
                    sc,
                    "DisplayString\\.vix",
                    vec![
                        ("Size", font.to_string()),
                        ("Invert\\ Color", b(*invert).into()),
                    ],
                    vec![("Text", v), ("X", sx), ("Y", sy)],
                );
            }
            ScreenCmd::Line {
                x1,
                y1,
                x2,
                y2,
                invert,
            } => {
                let a = self.num(sc, x1)?;
                let bb = self.num(sc, y1)?;
                let c2 = self.num(sc, x2)?;
                let d = self.num(sc, y2)?;
                self.display(
                    sc,
                    "DisplayLine\\.vix",
                    vec![("Invert\\ Color", b(*invert).into())],
                    vec![("X1", a), ("Y1", bb), ("X2", c2), ("Y2", d)],
                );
            }
            ScreenCmd::Rect { x, y, w, h, style } => {
                let a = self.num(sc, x)?;
                let bb = self.num(sc, y)?;
                let c2 = self.num(sc, w)?;
                let d = self.num(sc, h)?;
                self.display(
                    sc,
                    "DisplayRect\\.vix",
                    vec![
                        ("Fill", b(style.fill).into()),
                        ("Invert\\ Color", b(style.invert).into()),
                    ],
                    vec![("X", a), ("Y", bb), ("Width", c2), ("Height", d)],
                );
            }
            ScreenCmd::Circle { x, y, r, style } => {
                let a = self.num(sc, x)?;
                let bb = self.num(sc, y)?;
                let c2 = self.num(sc, r)?;
                self.display(
                    sc,
                    "DisplayCircle\\.vix",
                    vec![
                        ("Fill", b(style.fill).into()),
                        ("Invert\\ Color", b(style.invert).into()),
                    ],
                    vec![("X", a), ("Y", bb), ("Radius", c2)],
                );
            }
            ScreenCmd::Image { .. } => {}
            ScreenCmd::Pixel { x, y, invert } => {
                let a = self.num(sc, x)?;
                let bb = self.num(sc, y)?;
                self.display(
                    sc,
                    "DisplayPoint\\.vix",
                    vec![("Invert\\ Color", b(*invert).into())],
                    vec![("X", a), ("Y", bb)],
                );
            }
        }
        Ok(())
    }

    pub fn finish_warnings(&mut self) {
        if self.comments > 0 {
            self.warnings.push(format!(
                "ev3g.comments_dropped: {} comment(s) not exported (no verified EV3-G comment block)",
                self.comments
            ));
        }
        if self.updates > 0 {
            self.warnings.push(format!(
                "ev3g.update_dropped: {} screen.update() not exported (every EV3-G Display block updates the screen)",
                self.updates
            ));
        }
    }
}

/// Default (zero) initial value? EV3-G starts variables at 0 / False / "" / [].
pub(crate) fn is_default_init(l: &Literal) -> bool {
    match l {
        Literal::Number(v) => *v == 0.0,
        Literal::Bool(v) => !v,
        Literal::Text(s) => s.is_empty(),
        Literal::NumberArray(v) => v.is_empty(),
    }
}

/// Replaces calls of user blocks ("My Blocks") by their bodies. Parameters become hidden
/// global variables `<block>_<param>` set at the call site.
pub(crate) fn inline_calls(p: &Program, warnings: &mut Vec<String>) -> Program {
    let mut q = p.clone();
    if p.functions.is_empty() {
        return q;
    }
    let mut names: HashSet<String> = p.vars.iter().map(|v| v.name.clone()).collect();
    let mut map: HashMap<(String, String), String> = HashMap::new();
    for f in &p.functions {
        for prm in &f.params {
            let base = format!("{}_{}", f.name, prm.name);
            let mut name = base.clone();
            let mut k = 2;
            while names.contains(&name) {
                name = format!("{base}_{k}");
                k += 1;
            }
            names.insert(name.clone());
            let init = match prm.ty {
                Type::Number => Literal::Number(0.0),
                Type::Bool => Literal::Bool(false),
                Type::Text => Literal::Text(String::new()),
                Type::NumberArray => Literal::NumberArray(vec![]),
            };
            q.vars.push(VarDecl {
                id: BlockId(0),
                span: Span::default(),
                name: name.clone(),
                init,
                comments: vec![],
            });
            map.insert((f.name.clone(), prm.name.clone()), name);
        }
    }
    let mut used = HashSet::new();
    for t in &mut q.threads {
        t.body = inline_body(&t.body, p, &map, &mut used, 0);
    }
    for f in &p.functions {
        if !used.contains(&f.name) {
            warnings.push(format!(
                "ev3g.unused_block: My Block `{}` is never called and was not exported",
                f.name
            ));
        }
    }
    q.functions.clear();
    q
}

fn inline_body(
    body: &[Stmt],
    p: &Program,
    map: &HashMap<(String, String), String>,
    used: &mut HashSet<String>,
    depth: u32,
) -> Vec<Stmt> {
    let mut out = vec![];
    for s in body {
        match &s.kind {
            StmtKind::Call { name, args } if depth < 32 => {
                let Some(f) = p.function(name) else {
                    out.push(s.clone());
                    continue;
                };
                used.insert(f.name.clone());
                for (prm, a) in f.params.iter().zip(args) {
                    let var = map[&(f.name.clone(), prm.name.clone())].clone();
                    out.push(Stmt {
                        id: s.id,
                        span: s.span,
                        kind: StmtKind::Set {
                            var,
                            value: a.clone(),
                        },
                    });
                }
                let mut fb = f.body.clone();
                let ren: HashMap<String, String> = f
                    .params
                    .iter()
                    .map(|prm| {
                        (
                            prm.name.clone(),
                            map[&(f.name.clone(), prm.name.clone())].clone(),
                        )
                    })
                    .collect();
                rename_vars(&mut fb, &ren);
                out.extend(inline_body(&fb, p, map, used, depth + 1));
            }
            _ => {
                let mut s2 = s.clone();
                match &mut s2.kind {
                    StmtKind::If {
                        then_body,
                        else_body,
                        ..
                    } => {
                        *then_body = inline_body(then_body, p, map, used, depth);
                        *else_body = inline_body(else_body, p, map, used, depth);
                    }
                    StmtKind::Repeat { body, .. }
                    | StmtKind::Forever { body }
                    | StmtKind::While { body, .. }
                    | StmtKind::RepeatUntil { body, .. } => {
                        *body = inline_body(body, p, map, used, depth);
                    }
                    _ => {}
                }
                out.push(s2);
            }
        }
    }
    out
}

struct Rename<'m>(&'m HashMap<String, String>);
impl ev3_ir::visit::VisitorMut for Rename<'_> {
    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Set { var, .. }
            | StmtKind::SetIndex { var, .. }
            | StmtKind::Append { var, .. } => {
                if let Some(n) = self.0.get(var) {
                    *var = n.clone();
                }
            }
            _ => {}
        }
    }
    fn expr(&mut self, e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Var(v) | ExprKind::Index { var: v, .. } | ExprKind::Length { var: v } => {
                if let Some(n) = self.0.get(v) {
                    *v = n.clone();
                }
            }
            _ => {}
        }
    }
}

fn rename_vars(body: &mut [Stmt], map: &HashMap<String, String>) {
    ev3_ir::visit::visit_body_mut(body, &mut Rename(map));
}

/// EV3-G only lets a variable be named with `0-9 a-z A-Z`, space, `_` and `-` (its dialog
/// `VariableCreator` in NationalInstruments.X3.X3VI.Design refuses everything else, Chinese
/// included). Variables with other names get plain ones (`v1`, `v2` ...). Returns (old, new).
pub(crate) fn plain_var_names(p: &mut Program) -> Vec<(String, String)> {
    let plain = |n: &str| n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let mut taken: std::collections::HashSet<String> = p.vars.iter().map(|v| v.name.clone()).collect();
    let mut map = HashMap::new();
    let mut list = vec![];
    let mut k = 0;
    for v in &mut p.vars {
        if plain(&v.name) {
            continue;
        }
        let new = loop {
            k += 1;
            let n = format!("v{k}");
            if taken.insert(n.clone()) {
                break n;
            }
        };
        map.insert(v.name.clone(), new.clone());
        list.push((std::mem::replace(&mut v.name, new.clone()), new));
    }
    if !map.is_empty() {
        for t in &mut p.threads {
            rename_vars(&mut t.body, &map);
        }
        for f in &mut p.functions {
            rename_vars(&mut f.body, &map);
        }
    }
    list
}

/// Compiles a (checked, inlined) program into one diagram per thread.
pub(crate) fn compile<'a>(p: &Program, opts: &'a ExportOptions) -> R<(Vec<Thread>, Compiler<'a>)> {
    let mut c = Compiler::new(p, opts);
    // ids inside preserved EV3-G XML (Unsupported) must not collide with new ids
    let mut max = 0u32;
    for t in &p.threads {
        walk_stmts(&t.body, &mut |s| {
            if let StmtKind::Unsupported { xml, .. } = &s.kind {
                for part in xml.split("Id=\"").skip(1) {
                    let digits: String = part
                        .chars()
                        .skip(1)
                        .take_while(|c| c.is_ascii_digit())
                        .collect();
                    if let Ok(v) = digits.parse::<u32>() {
                        max = max.max(v);
                    }
                }
            }
        });
    }
    c.ids.reserve(max);
    let inits: Vec<VarDecl> = p
        .vars
        .iter()
        .filter(|v| !is_default_init(&v.init))
        .cloned()
        .collect();
    if p.threads.len() > 1 && !inits.is_empty() {
        c.warnings.push(
            "ev3g.thread_init: initial values are set by blocks at the start of the first Start block; the other Start blocks run at the same time"
                .into(),
        );
    }
    let mut threads = vec![];
    for (k, t) in p.threads.iter().enumerate() {
        let scope = c.thread(&t.body, if k == 0 { &inits } else { &[] })?;
        let id = if k == 0 {
            "n1".to_string()
        } else {
            c.ids.node()
        };
        let start = Node::new(id, Tag::Start, Role::Start, "X3\\.Lib:StartBlockTest");
        threads.push(Thread {
            start,
            chain: scope,
        });
    }
    c.finish_warnings();
    Ok((threads, c))
}
