//! Tree walking helpers: id assignment, span stripping, lookups by id.

use crate::ast::*;

/// Calls `f` for every statement (pre-order), including nested bodies.
pub fn walk_stmts<'a>(body: &'a [Stmt], f: &mut dyn FnMut(&'a Stmt)) {
    for s in body {
        f(s);
        for b in child_bodies(&s.kind) {
            walk_stmts(b, f);
        }
    }
}

/// Child statement bodies of a statement (if/loops).
pub fn child_bodies(k: &StmtKind) -> Vec<&Vec<Stmt>> {
    match k {
        StmtKind::If { then_body, else_body, .. } => vec![then_body, else_body],
        StmtKind::Repeat { body, .. }
        | StmtKind::Forever { body }
        | StmtKind::While { body, .. }
        | StmtKind::RepeatUntil { body, .. } => vec![body],
        _ => vec![],
    }
}

pub fn child_bodies_mut(k: &mut StmtKind) -> Vec<&mut Vec<Stmt>> {
    match k {
        StmtKind::If { then_body, else_body, .. } => vec![then_body, else_body],
        StmtKind::Repeat { body, .. }
        | StmtKind::Forever { body }
        | StmtKind::While { body, .. }
        | StmtKind::RepeatUntil { body, .. } => vec![body],
        _ => vec![],
    }
}

/// Direct expression operands of a statement, in source order.
pub fn stmt_exprs(k: &StmtKind) -> Vec<&Expr> {
    let mut v: Vec<&Expr> = vec![];
    match k {
        StmtKind::Set { value, .. } | StmtKind::Append { value, .. } => v.push(value),
        StmtKind::SetIndex { index, value, .. } => {
            v.push(index);
            v.push(value)
        }
        StmtKind::If { cond, .. } | StmtKind::While { cond, .. } | StmtKind::RepeatUntil { cond, .. } => v.push(cond),
        StmtKind::Repeat { count, .. } => v.push(count),
        StmtKind::Wait(Wait::Seconds(e)) | StmtKind::Wait(Wait::Until(e)) => v.push(e),
        StmtKind::Motor(m) => match &m.action {
            MotorAction::On { power } | MotorAction::Raw { power } => v.push(power),
            MotorAction::OnFor { power, amount, .. } => {
                v.push(power);
                v.push(amount)
            }
            MotorAction::Off { .. } | MotorAction::ResetRotation => {}
        },
        StmtKind::Move(m) => match &m.action {
            MoveAction::On { a, b } => {
                v.push(a);
                v.push(b)
            }
            MoveAction::OnFor { a, b, amount, .. } => {
                v.push(a);
                v.push(b);
                v.push(amount)
            }
            MoveAction::Off { .. } => {}
        },
        StmtKind::Screen(s) => match s {
            ScreenCmd::Clear | ScreenCmd::Update => {}
            ScreenCmd::Text { value, x, y, .. } => v.extend([value, x, y]),
            ScreenCmd::Line { x1, y1, x2, y2, .. } => v.extend([x1, y1, x2, y2]),
            ScreenCmd::Rect { x, y, w, h, .. } => v.extend([x, y, w, h]),
            ScreenCmd::Circle { x, y, r, .. } => v.extend([x, y, r]),
            ScreenCmd::Pixel { x, y, .. } | ScreenCmd::Image { x, y, .. } => v.extend([x, y]),
        },
        StmtKind::Sound(SoundCmd::Tone { freq, seconds, volume, .. }) => v.extend([freq, seconds, volume]),
        StmtKind::Call { args, .. } => v.extend(args.iter()),
        _ => {}
    }
    v
}

pub fn stmt_exprs_mut(k: &mut StmtKind) -> Vec<&mut Expr> {
    let mut v: Vec<&mut Expr> = vec![];
    match k {
        StmtKind::Set { value, .. } | StmtKind::Append { value, .. } => v.push(value),
        StmtKind::SetIndex { index, value, .. } => {
            v.push(index);
            v.push(value)
        }
        StmtKind::If { cond, .. } | StmtKind::While { cond, .. } | StmtKind::RepeatUntil { cond, .. } => v.push(cond),
        StmtKind::Repeat { count, .. } => v.push(count),
        StmtKind::Wait(Wait::Seconds(e)) | StmtKind::Wait(Wait::Until(e)) => v.push(e),
        StmtKind::Motor(m) => match &mut m.action {
            MotorAction::On { power } | MotorAction::Raw { power } => v.push(power),
            MotorAction::OnFor { power, amount, .. } => {
                v.push(power);
                v.push(amount)
            }
            MotorAction::Off { .. } | MotorAction::ResetRotation => {}
        },
        StmtKind::Move(m) => match &mut m.action {
            MoveAction::On { a, b } => {
                v.push(a);
                v.push(b)
            }
            MoveAction::OnFor { a, b, amount, .. } => {
                v.push(a);
                v.push(b);
                v.push(amount)
            }
            MoveAction::Off { .. } => {}
        },
        StmtKind::Screen(s) => match s {
            ScreenCmd::Clear | ScreenCmd::Update => {}
            ScreenCmd::Text { value, x, y, .. } => v.extend([value, x, y]),
            ScreenCmd::Line { x1, y1, x2, y2, .. } => v.extend([x1, y1, x2, y2]),
            ScreenCmd::Rect { x, y, w, h, .. } => v.extend([x, y, w, h]),
            ScreenCmd::Circle { x, y, r, .. } => v.extend([x, y, r]),
            ScreenCmd::Pixel { x, y, .. } | ScreenCmd::Image { x, y, .. } => v.extend([x, y]),
        },
        StmtKind::Sound(SoundCmd::Tone { freq, seconds, volume, .. }) => v.extend([freq, seconds, volume]),
        StmtKind::Call { args, .. } => v.extend(args.iter_mut()),
        _ => {}
    }
    v
}

pub fn expr_children(e: &Expr) -> Vec<&Expr> {
    match &e.kind {
        ExprKind::Index { index, .. } => vec![index],
        ExprKind::Unary { arg, .. } => vec![arg],
        ExprKind::Binary { lhs, rhs, .. } => vec![lhs, rhs],
        ExprKind::Func { args, .. } => args.iter().collect(),
        _ => vec![],
    }
}

fn expr_children_mut(e: &mut Expr) -> Vec<&mut Expr> {
    match &mut e.kind {
        ExprKind::Index { index, .. } => vec![index],
        ExprKind::Unary { arg, .. } => vec![arg],
        ExprKind::Binary { lhs, rhs, .. } => vec![lhs, rhs],
        ExprKind::Func { args, .. } => args.iter_mut().collect(),
        _ => vec![],
    }
}

/// Pre-order walk over an expression tree.
pub fn walk_expr<'a>(e: &'a Expr, f: &mut dyn FnMut(&'a Expr)) {
    f(e);
    for c in expr_children(e) {
        walk_expr(c, f);
    }
}

/// Mutable visitor used for id assignment / span stripping.
pub trait VisitorMut {
    fn stmt(&mut self, _s: &mut Stmt) {}
    fn expr(&mut self, _e: &mut Expr) {}
    fn var(&mut self, _v: &mut VarDecl) {}
    fn image(&mut self, _v: &mut ImageDecl) {}
    fn function(&mut self, _f: &mut Function) {}
    fn thread(&mut self, _t: &mut Thread) {}
}

fn visit_expr_mut(e: &mut Expr, v: &mut dyn VisitorMut) {
    v.expr(e);
    for c in expr_children_mut(e) {
        visit_expr_mut(c, v);
    }
}

pub fn visit_body_mut(body: &mut [Stmt], v: &mut dyn VisitorMut) {
    for s in body {
        v.stmt(s);
        for e in stmt_exprs_mut(&mut s.kind) {
            visit_expr_mut(e, v);
        }
        for b in child_bodies_mut(&mut s.kind) {
            visit_body_mut(b, v);
        }
    }
}

pub fn visit_program_mut(p: &mut Program, v: &mut dyn VisitorMut) {
    for d in &mut p.vars {
        v.var(d);
    }
    for d in &mut p.images {
        v.image(d);
    }
    for f in &mut p.functions {
        v.function(f);
        visit_body_mut(&mut f.body, v);
    }
    for t in &mut p.threads {
        v.thread(t);
        visit_body_mut(&mut t.body, v);
    }
}

struct Renumber(u32);
impl Renumber {
    fn next(&mut self) -> BlockId {
        self.0 += 1;
        BlockId(self.0)
    }
}
impl VisitorMut for Renumber {
    fn stmt(&mut self, s: &mut Stmt) {
        s.id = self.next();
    }
    fn expr(&mut self, e: &mut Expr) {
        e.id = self.next();
    }
    fn var(&mut self, d: &mut VarDecl) {
        d.id = self.next();
    }
    fn image(&mut self, d: &mut ImageDecl) {
        d.id = self.next();
    }
    fn function(&mut self, f: &mut Function) {
        f.id = self.next();
    }
    fn thread(&mut self, t: &mut Thread) {
        t.id = self.next();
    }
}

struct StripSpans;
impl VisitorMut for StripSpans {
    fn stmt(&mut self, s: &mut Stmt) {
        s.span = Span::default();
    }
    fn expr(&mut self, e: &mut Expr) {
        e.span = Span::default();
    }
    fn var(&mut self, d: &mut VarDecl) {
        d.span = Span::default();
    }
    fn image(&mut self, d: &mut ImageDecl) {
        d.span = Span::default();
    }
    fn function(&mut self, f: &mut Function) {
        f.span = Span::default();
    }
    fn thread(&mut self, t: &mut Thread) {
        t.span = Span::default();
    }
}

struct MaxId(u32);
impl VisitorMut for MaxId {
    fn stmt(&mut self, s: &mut Stmt) {
        self.0 = self.0.max(s.id.0)
    }
    fn expr(&mut self, e: &mut Expr) {
        self.0 = self.0.max(e.id.0)
    }
    fn var(&mut self, d: &mut VarDecl) {
        self.0 = self.0.max(d.id.0)
    }
    fn image(&mut self, d: &mut ImageDecl) {
        self.0 = self.0.max(d.id.0)
    }
    fn function(&mut self, f: &mut Function) {
        self.0 = self.0.max(f.id.0)
    }
    fn thread(&mut self, t: &mut Thread) {
        self.0 = self.0.max(t.id.0)
    }
}

impl Program {
    /// Assigns ids 1.. in traversal order (vars, functions, threads; pre-order).
    pub fn renumber(&mut self) {
        visit_program_mut(self, &mut Renumber(0));
    }
    /// Sets all spans to zero (for comparing programs regardless of text layout).
    pub fn strip_spans(&mut self) {
        visit_program_mut(self, &mut StripSpans);
    }
    /// Normalised copy: ids renumbered, spans stripped. Two programs with the same
    /// structure compare equal after normalisation.
    pub fn normalized(&self) -> Program {
        let mut p = self.clone();
        p.renumber();
        p.strip_spans();
        p
    }
    /// Largest id in use (the GUI allocates new ids above it).
    pub fn max_id(&self) -> BlockId {
        let mut p = self.clone();
        let mut m = MaxId(0);
        visit_program_mut(&mut p, &mut m);
        BlockId(m.0)
    }
    pub fn var(&self, name: &str) -> Option<&VarDecl> {
        self.vars.iter().find(|v| v.name == name)
    }
    pub fn function(&self, name: &str) -> Option<&Function> {
        self.functions.iter().find(|f| f.name == name)
    }
    /// Finds a statement by id anywhere in the program.
    pub fn find_stmt(&self, id: BlockId) -> Option<&Stmt> {
        let mut found = None;
        let bodies = self.functions.iter().map(|f| &f.body).chain(self.threads.iter().map(|t| &t.body));
        for b in bodies {
            walk_stmts(b, &mut |s| {
                if s.id == id && found.is_none() {
                    found = Some(s)
                }
            });
        }
        found
    }
    /// Number of statements (blocks) in the program, used for size budgets.
    pub fn stmt_count(&self) -> usize {
        let mut n = 0;
        for b in self.functions.iter().map(|f| &f.body).chain(self.threads.iter().map(|t| &t.body)) {
            walk_stmts(b, &mut |_| n += 1);
        }
        n
    }
}
