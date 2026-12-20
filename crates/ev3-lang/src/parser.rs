//! Recursive-descent parser: tokens → `ev3_ir::Program`.

use crate::lexer::{Tok, Token};
use ev3_ir::*;

#[derive(Clone, Debug)]
struct Arg {
    name: Option<(String, Span)>,
    value: Expr,
}

#[derive(Clone, Debug)]
enum Seg {
    Name(String, Span),
    Call(Vec<Arg>, Span),
    Index(Box<Expr>, Span),
}

impl Seg {
    fn span(&self) -> Span {
        match self {
            Seg::Name(_, s) | Seg::Call(_, s) | Seg::Index(_, s) => *s,
        }
    }
}

pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
    pub diags: Vec<Diagnostic>,
}

type PResult<T> = Result<T, Diagnostic>;

const OBJECTS: &[&str] = &[
    "motor", "medium", "tank", "steer", "screen", "sound", "light", "touch", "color", "ultrasonic", "gyro", "infrared",
    "button", "timer",
];

fn tok_desc(t: &Tok) -> String {
    match t {
        Tok::Name(n) => format!("「{n}」"),
        Tok::Number(_, s) => s.clone(),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Op(o) => format!("「{o}」"),
        Tok::Newline => "line end / 行尾".into(),
        Tok::Indent => "indent / 縮排".into(),
        Tok::Dedent => "dedent / 取消縮排".into(),
        Tok::Comment(_) => "#".into(),
        Tok::Eof => "end of file / 檔案結尾".into(),
    }
}

impl Parser {
    pub fn new(toks: Vec<Token>) -> Self {
        Parser { toks, pos: 0, diags: vec![] }
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        &self.toks[(self.pos + n).min(self.toks.len() - 1)].tok
    }
    fn span(&self) -> Span {
        self.toks[self.pos].span
    }
    fn prev_span(&self) -> Span {
        self.toks[self.pos.saturating_sub(1)].span
    }
    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Tok::Op(o) if *o == op)
    }
    fn is_name(&self, n: &str) -> bool {
        matches!(self.peek(), Tok::Name(x) if x == n)
    }
    fn expected(&self, what: &str) -> Diagnostic {
        Diagnostic::error("parse.expected", self.span()).arg("expected", what).arg("found", tok_desc(self.peek()))
    }
    fn expect_op(&mut self, op: &'static str) -> PResult<Span> {
        if self.is_op(op) {
            Ok(self.bump().span)
        } else {
            Err(self.expected(&format!("「{op}」")))
        }
    }
    fn expect_name(&mut self) -> PResult<(String, Span)> {
        match self.peek().clone() {
            Tok::Name(n) => {
                let s = self.bump().span;
                Ok((n, s))
            }
            _ => Err(self.expected("name / 名稱")),
        }
    }
    fn expect_newline(&mut self) -> PResult<()> {
        match self.peek() {
            Tok::Newline => {
                self.bump();
                Ok(())
            }
            Tok::Eof => Ok(()),
            _ => Err(self.expected("line end / 行尾")),
        }
    }

    /// Skips to the end of the current logical line (and a following indented block).
    fn recover(&mut self) {
        loop {
            match self.peek() {
                Tok::Newline => {
                    self.bump();
                    break;
                }
                Tok::Eof => return,
                Tok::Dedent => return,
                _ => {
                    self.bump();
                }
            }
        }
        if matches!(self.peek(), Tok::Indent) {
            let mut depth = 0;
            loop {
                match self.peek() {
                    Tok::Indent => depth += 1,
                    Tok::Dedent => {
                        depth -= 1;
                        if depth == 0 {
                            self.bump();
                            break;
                        }
                    }
                    Tok::Eof => break,
                    _ => {}
                }
                self.bump();
            }
        }
    }

    // ------------------------------------------------------------------ program

    pub fn program(&mut self) -> Program {
        let mut p = Program { threads: vec![Thread::default()], ..Program::default() };
        let mut comments: Vec<String> = vec![];
        loop {
            match self.peek().clone() {
                Tok::Eof => break,
                Tok::Newline => {
                    self.bump();
                }
                Tok::Comment(c) => {
                    self.bump();
                    comments.push(c);
                }
                Tok::Indent => {
                    let sp = self.span();
                    self.diags.push(Diagnostic::error("parse.unexpected_indent", sp));
                    self.bump();
                }
                Tok::Dedent => {
                    self.bump();
                }
                Tok::Name(n) if n == "var" => match self.var_decl() {
                    Ok(mut v) => {
                        v.comments = std::mem::take(&mut comments);
                        p.vars.push(v)
                    }
                    Err(d) => {
                        self.diags.push(d);
                        self.recover()
                    }
                },
                Tok::Name(n) if n == "image" && matches!(self.peek_at(1), Tok::Name(_)) && matches!(self.peek_at(2), Tok::Op("=")) => match self.image_decl() {
                    Ok(mut v) => {
                        v.comments = std::mem::take(&mut comments);
                        p.images.push(v)
                    }
                    Err(d) => {
                        self.diags.push(d);
                        self.recover()
                    }
                },
                Tok::Name(n) if n == "def" => match self.function() {
                    Ok(mut f) => {
                        f.comments = std::mem::take(&mut comments);
                        p.functions.push(f)
                    }
                    Err(d) => {
                        self.diags.push(d);
                        self.recover()
                    }
                },
                Tok::Name(n) if n == "thread" && matches!(self.peek_at(1), Tok::Op(":")) => {
                    let sp = self.bump().span;
                    let r = self.expect_op(":").and_then(|_| self.block());
                    match r {
                        Ok(body) => p.threads.push(Thread { id: BlockId(0), span: sp, body, comments: std::mem::take(&mut comments) }),
                        Err(d) => {
                            self.diags.push(d);
                            self.recover()
                        }
                    }
                }
                _ => {
                    for c in comments.drain(..) {
                        p.threads[0].body.push(Stmt::new(StmtKind::Comment(c)));
                    }
                    if let Some(s) = self.statement() {
                        p.threads[0].body.push(s);
                    }
                }
            }
        }
        p.trailing_comments = comments;
        p.renumber();
        p
    }

    fn var_decl(&mut self) -> PResult<VarDecl> {
        let start = self.bump().span;
        let (name, _) = self.expect_name()?;
        self.expect_op("=")?;
        let lit_span = self.span();
        let init = self.literal().ok_or_else(|| Diagnostic::error("parse.var_literal", lit_span))?;
        let end = self.prev_span();
        self.expect_newline()?;
        Ok(VarDecl { id: BlockId(0), span: start.to(end), name, init, comments: vec![] })
    }

    /// `image logo = "30x20:5,3,2"`
    fn image_decl(&mut self) -> PResult<ImageDecl> {
        let start = self.bump().span;
        let (name, _) = self.expect_name()?;
        self.expect_op("=")?;
        let lit_span = self.span();
        let text = match self.peek().clone() {
            Tok::Str(s) => {
                self.bump();
                s
            }
            _ => return Err(Diagnostic::error("parse.image_literal", lit_span)),
        };
        let end = self.prev_span();
        self.expect_newline()?;
        let mut im = ImageDecl::from_literal(&name, &text).ok_or_else(|| Diagnostic::error("parse.image_literal", lit_span))?;
        im.span = start.to(end);
        Ok(im)
    }

    fn literal(&mut self) -> Option<Literal> {
        let neg = if self.is_op("-") {
            self.bump();
            true
        } else {
            false
        };
        match self.peek().clone() {
            Tok::Number(v, _) => {
                self.bump();
                Some(Literal::Number(if neg { -v } else { v }))
            }
            _ if neg => None,
            Tok::Str(s) => {
                self.bump();
                Some(Literal::Text(s))
            }
            Tok::Name(n) if n == "True" || n == "true" => {
                self.bump();
                Some(Literal::Bool(true))
            }
            Tok::Name(n) if n == "False" || n == "false" => {
                self.bump();
                Some(Literal::Bool(false))
            }
            Tok::Op("[") => {
                self.bump();
                let mut items = vec![];
                while !self.is_op("]") {
                    let neg = if self.is_op("-") {
                        self.bump();
                        true
                    } else {
                        false
                    };
                    match self.peek().clone() {
                        Tok::Number(v, _) => {
                            self.bump();
                            items.push(if neg { -v } else { v });
                        }
                        _ => return None,
                    }
                    if self.is_op(",") {
                        self.bump();
                    } else if !self.is_op("]") {
                        return None;
                    }
                }
                self.bump();
                Some(Literal::NumberArray(items))
            }
            _ => None,
        }
    }

    fn function(&mut self) -> PResult<Function> {
        let start = self.bump().span;
        let (name, _) = self.expect_name()?;
        self.expect_op("(")?;
        let mut params = vec![];
        while !self.is_op(")") {
            let (pname, _) = self.expect_name()?;
            let mut ty = Type::Number;
            if self.is_op(":") {
                self.bump();
                let (tn, ts) = self.expect_name()?;
                ty = match tn.as_str() {
                    "number" => Type::Number,
                    "bool" => Type::Bool,
                    "text" => Type::Text,
                    _ => return Err(Diagnostic::error("parse.bad_type", ts).arg("name", tn)),
                };
            }
            params.push(Param { name: pname, ty });
            if self.is_op(",") {
                self.bump();
            } else if !self.is_op(")") {
                return Err(self.expected("「,」 / 「)」"));
            }
        }
        self.bump();
        let end = self.expect_op(":")?;
        let body = self.block()?;
        Ok(Function { id: BlockId(0), span: start.to(end), name, params, body, comments: vec![] })
    }

    /// NEWLINE INDENT statements DEDENT
    fn block(&mut self) -> PResult<Vec<Stmt>> {
        // comments right after the header line come before the INDENT
        let mut pre = vec![];
        if !matches!(self.peek(), Tok::Newline) {
            return Err(self.expected("line end / 行尾"));
        }
        self.bump();
        while let Tok::Comment(c) = self.peek().clone() {
            self.bump();
            pre.push(Stmt::new(StmtKind::Comment(c)));
        }
        if !matches!(self.peek(), Tok::Indent) {
            return Err(Diagnostic::error("parse.expected_block", self.span()));
        }
        self.bump();
        let mut body = pre;
        loop {
            match self.peek().clone() {
                Tok::Dedent => {
                    self.bump();
                    break;
                }
                Tok::Eof => break,
                Tok::Newline => {
                    self.bump();
                }
                Tok::Comment(c) => {
                    let sp = self.bump().span;
                    body.push(Stmt { id: BlockId(0), span: sp, kind: StmtKind::Comment(c) });
                }
                Tok::Indent => {
                    let sp = self.span();
                    self.diags.push(Diagnostic::error("parse.unexpected_indent", sp));
                    self.bump();
                }
                Tok::Name(n) if n == "var" || n == "def" || n == "image" || (n == "thread" && matches!(self.peek_at(1), Tok::Op(":"))) => {
                    let sp = self.span();
                    let what = n.clone();
                    self.diags.push(Diagnostic::error("parse.top_level_only", sp).arg("what", what));
                    self.recover();
                }
                _ => {
                    if let Some(s) = self.statement() {
                        body.push(s);
                    }
                }
            }
        }
        Ok(body)
    }

    // ------------------------------------------------------------------ statements

    fn statement(&mut self) -> Option<Stmt> {
        let start = self.span();
        match self.statement_inner() {
            Ok(Some(kind)) => Some(Stmt { id: BlockId(0), span: start.to(self.prev_span_for(start)), kind }),
            Ok(None) => None,
            Err(d) => {
                self.diags.push(d);
                self.recover();
                None
            }
        }
    }

    fn prev_span_for(&self, start: Span) -> Span {
        // span of the last token of the statement header (before NEWLINE / block)
        let mut i = self.pos.saturating_sub(1);
        while i > 0 && matches!(self.toks[i].tok, Tok::Newline | Tok::Dedent | Tok::Indent | Tok::Comment(_)) {
            i -= 1;
        }
        let s = self.toks[i].span;
        if s.start < start.start {
            start
        } else {
            s
        }
    }

    fn statement_inner(&mut self) -> PResult<Option<StmtKind>> {
        let kw = match self.peek() {
            Tok::Name(n) => n.clone(),
            _ => String::new(),
        };
        match kw.as_str() {
            "pass" => {
                self.bump();
                self.expect_newline()?;
                Ok(None)
            }
            "break" => {
                self.bump();
                self.expect_newline()?;
                Ok(Some(StmtKind::Break))
            }
            "stop" => {
                self.bump();
                self.expect_newline()?;
                Ok(Some(StmtKind::Stop))
            }
            "forever" => {
                self.bump();
                self.expect_op(":")?;
                Ok(Some(StmtKind::Forever { body: self.block()? }))
            }
            "while" => {
                self.bump();
                let cond = self.expr()?;
                self.expect_op(":")?;
                Ok(Some(StmtKind::While { cond, body: self.block()? }))
            }
            "repeat" => {
                self.bump();
                if self.is_name("until") {
                    self.bump();
                    let cond = self.expr()?;
                    self.expect_op(":")?;
                    Ok(Some(StmtKind::RepeatUntil { cond, body: self.block()? }))
                } else {
                    let count = self.expr()?;
                    self.expect_op(":")?;
                    Ok(Some(StmtKind::Repeat { count, body: self.block()? }))
                }
            }
            "if" => {
                self.bump();
                self.if_rest().map(Some)
            }
            "wait" => {
                self.bump();
                if self.is_name("until") {
                    self.bump();
                    let c = self.expr()?;
                    self.expect_newline()?;
                    Ok(Some(StmtKind::Wait(Wait::Until(c))))
                } else {
                    let e = self.expr()?;
                    self.expect_newline()?;
                    Ok(Some(StmtKind::Wait(Wait::Seconds(e))))
                }
            }
            "elif" | "else" => {
                Err(Diagnostic::error("parse.unknown_statement", self.span()).arg("found", kw))
            }
            _ => {
                if !matches!(self.peek(), Tok::Name(_)) {
                    return Err(Diagnostic::error("parse.unknown_statement", self.span()).arg("found", tok_desc(self.peek())));
                }
                let chain_start = self.span();
                let chain = self.chain()?;
                if self.is_op("=") {
                    let eq = self.bump().span;
                    let value = self.expr()?;
                    self.expect_newline()?;
                    return match chain.as_slice() {
                        [Seg::Name(v, _)] => Ok(Some(StmtKind::Set { var: v.clone(), value })),
                        [Seg::Name(v, _), Seg::Index(i, _)] => {
                            Ok(Some(StmtKind::SetIndex { var: v.clone(), index: (**i).clone(), value }))
                        }
                        _ => Err(Diagnostic::error("parse.assign_target", chain_start.to(eq))),
                    };
                }
                let k = self.chain_stmt(&chain, chain_start)?;
                self.expect_newline()?;
                Ok(Some(k))
            }
        }
    }

    fn if_rest(&mut self) -> PResult<StmtKind> {
        let cond = self.expr()?;
        self.expect_op(":")?;
        let then_body = self.block()?;
        let mut else_body = vec![];
        if self.is_name("elif") {
            let sp = self.bump().span;
            let k = self.if_rest()?;
            else_body.push(Stmt { id: BlockId(0), span: sp, kind: k });
        } else if self.is_name("else") {
            self.bump();
            self.expect_op(":")?;
            else_body = self.block()?;
        }
        Ok(StmtKind::If { cond, then_body, else_body })
    }

    // ------------------------------------------------------------------ chains

    /// name ( '.' name | '(' args ')' | '[' expr ']' )*
    fn chain(&mut self) -> PResult<Vec<Seg>> {
        let (n, s) = self.expect_name()?;
        let mut segs = vec![Seg::Name(n, s)];
        loop {
            if self.is_op(".") {
                self.bump();
                // ports like `motor.B` or pairs like `tank.BC` are names; `.1` is not allowed
                let (n, s) = self.expect_name()?;
                segs.push(Seg::Name(n, s));
            } else if self.is_op("(") {
                let start = self.bump().span;
                let mut args = vec![];
                while !self.is_op(")") {
                    let name = if matches!(self.peek(), Tok::Name(_)) && matches!(self.peek_at(1), Tok::Op("=")) {
                        let (n, s) = self.expect_name()?;
                        self.bump();
                        Some((n, s))
                    } else {
                        None
                    };
                    let value = self.expr()?;
                    args.push(Arg { name, value });
                    if self.is_op(",") {
                        self.bump();
                    } else if !self.is_op(")") {
                        return Err(self.expected("「,」 / 「)」"));
                    }
                }
                let end = self.bump().span;
                segs.push(Seg::Call(args, start.to(end)));
            } else if self.is_op("[") {
                let start = self.bump().span;
                let e = self.expr()?;
                let end = self.expect_op("]")?;
                segs.push(Seg::Index(Box::new(e), start.to(end)));
            } else {
                break;
            }
        }
        Ok(segs)
    }

    fn chain_stmt(&mut self, chain: &[Seg], span: Span) -> PResult<StmtKind> {
        let name = |i: usize| match chain.get(i) {
            Some(Seg::Name(n, _)) => Some(n.as_str()),
            _ => None,
        };
        let head = name(0).unwrap_or("");
        let unknown_member = |obj: &str, seg: &Seg| {
            let m = match seg {
                Seg::Name(n, _) => n.clone(),
                Seg::Call(..) => "(...)".into(),
                Seg::Index(..) => "[...]".into(),
            };
            Diagnostic::error("parse.unknown_member", seg.span()).arg("object", obj).arg("member", m)
        };
        match head {
            "motor" | "medium" => {
                let (port, method, args, cs) = match chain {
                    [_, Seg::Name(p, ps), Seg::Name(m, _), Seg::Call(a, cs)] => (motor_port(p, *ps)?, m.as_str(), a, *cs),
                    _ => return Err(unknown_member(head, chain.get(1).unwrap_or(&chain[0]))),
                };
                let kind = if head == "motor" { MotorKind::Large } else { MotorKind::Medium };
                let action = self.motor_action(method, args, cs, chain[2].span())?;
                Ok(StmtKind::Motor(MotorCmd { kind, port, action }))
            }
            "tank" | "steer" => {
                let (left, right, method, args, cs) = match chain {
                    [_, Seg::Name(p, ps), Seg::Name(m, _), Seg::Call(a, cs)] => {
                        let (l, r) = motor_pair(p, *ps)?;
                        (l, r, m.as_str(), a, *cs)
                    }
                    _ => return Err(unknown_member(head, chain.get(1).unwrap_or(&chain[0]))),
                };
                let style = if head == "tank" { MoveStyle::Tank } else { MoveStyle::Steer };
                let (an, bn) = if head == "tank" { ("left", "right") } else { ("steering", "power") };
                let action = match method {
                    "on" => {
                        let v = bind(method, args, cs, &[an, bn], &[])?;
                        MoveAction::On { a: v[0].clone().unwrap(), b: v[1].clone().unwrap() }
                    }
                    "on_for_degrees" | "on_for_rotations" | "on_for_seconds" => {
                        let unit = unit_of(method);
                        let v = bind(method, args, cs, &[an, bn, unit_param(unit)], &["brake"])?;
                        MoveAction::OnFor {
                            a: v[0].clone().unwrap(),
                            b: v[1].clone().unwrap(),
                            amount: v[2].clone().unwrap(),
                            unit,
                            brake: const_bool(&v[3], true, "brake")?,
                        }
                    }
                    "off" => {
                        bind(method, args, cs, &[], &[])?;
                        MoveAction::Off { brake: true }
                    }
                    "coast" => {
                        bind(method, args, cs, &[], &[])?;
                        MoveAction::Off { brake: false }
                    }
                    _ => return Err(unknown_member(head, &chain[2])),
                };
                Ok(StmtKind::Move(MoveCmd { style, left, right, action }))
            }
            "screen" => {
                let (method, args, cs) = match chain {
                    [_, Seg::Name(m, _), Seg::Call(a, cs)] => (m.as_str(), a, *cs),
                    _ => return Err(unknown_member(head, chain.get(1).unwrap_or(&chain[0]))),
                };
                let c = match method {
                    "clear" => {
                        bind(method, args, cs, &[], &[])?;
                        ScreenCmd::Clear
                    }
                    "update" => {
                        bind(method, args, cs, &[], &[])?;
                        ScreenCmd::Update
                    }
                    "text" => {
                        let v = bind(method, args, cs, &["value", "x", "y"], &["font", "invert"])?;
                        ScreenCmd::Text {
                            value: v[0].clone().unwrap(),
                            x: v[1].clone().unwrap(),
                            y: v[2].clone().unwrap(),
                            font: const_int(&v[3], 0, "font")? as u8,
                            invert: const_bool(&v[4], false, "invert")?,
                        }
                    }
                    "line" => {
                        let v = bind(method, args, cs, &["x1", "y1", "x2", "y2"], &["invert"])?;
                        ScreenCmd::Line {
                            x1: v[0].clone().unwrap(),
                            y1: v[1].clone().unwrap(),
                            x2: v[2].clone().unwrap(),
                            y2: v[3].clone().unwrap(),
                            invert: const_bool(&v[4], false, "invert")?,
                        }
                    }
                    "rect" => {
                        let v = bind(method, args, cs, &["x", "y", "width", "height"], &["fill", "invert"])?;
                        ScreenCmd::Rect {
                            x: v[0].clone().unwrap(),
                            y: v[1].clone().unwrap(),
                            w: v[2].clone().unwrap(),
                            h: v[3].clone().unwrap(),
                            style: DrawStyle { fill: const_bool(&v[4], false, "fill")?, invert: const_bool(&v[5], false, "invert")? },
                        }
                    }
                    "circle" => {
                        let v = bind(method, args, cs, &["x", "y", "radius"], &["fill", "invert"])?;
                        ScreenCmd::Circle {
                            x: v[0].clone().unwrap(),
                            y: v[1].clone().unwrap(),
                            r: v[2].clone().unwrap(),
                            style: DrawStyle { fill: const_bool(&v[3], false, "fill")?, invert: const_bool(&v[4], false, "invert")? },
                        }
                    }
                    "image" => {
                        let v = bind(method, args, cs, &["name", "x", "y"], &["invert"])?;
                        let name = match &v[0].as_ref().unwrap().kind {
                            ExprKind::Var(n) => n.clone(),
                            ExprKind::Text(n) => n.clone(),
                            _ => return Err(Diagnostic::error("parse.image_name", cs)),
                        };
                        ScreenCmd::Image { name, x: v[1].clone().unwrap(), y: v[2].clone().unwrap(), invert: const_bool(&v[3], false, "invert")? }
                    }
                    "pixel" => {
                        let v = bind(method, args, cs, &["x", "y"], &["invert"])?;
                        ScreenCmd::Pixel { x: v[0].clone().unwrap(), y: v[1].clone().unwrap(), invert: const_bool(&v[2], false, "invert")? }
                    }
                    _ => return Err(unknown_member(head, &chain[1])),
                };
                Ok(StmtKind::Screen(c))
            }
            "sound" => match chain {
                [_, Seg::Name(m, _), Seg::Call(a, cs)] if m == "tone" => {
                    let v = bind(m, a, *cs, &["frequency", "seconds"], &["volume", "wait"])?;
                    Ok(StmtKind::Sound(SoundCmd::Tone {
                        freq: v[0].clone().unwrap(),
                        seconds: v[1].clone().unwrap(),
                        volume: v[2].clone().unwrap_or_else(|| Expr::num(100.0)),
                        wait: const_bool(&v[3], true, "wait")?,
                    }))
                }
                [_, Seg::Name(m, _), Seg::Call(a, cs)] if m == "stop" => {
                    bind(m, a, *cs, &[], &[])?;
                    Ok(StmtKind::Sound(SoundCmd::Stop))
                }
                _ => Err(unknown_member(head, chain.get(1).unwrap_or(&chain[0]))),
            },
            "light" => match chain {
                [_, Seg::Name(m, ms), Seg::Call(a, cs)] => {
                    let color = match m.as_str() {
                        "green" => Some(LightColor::Green),
                        "orange" => Some(LightColor::Orange),
                        "red" => Some(LightColor::Red),
                        "off" => None,
                        _ => return Err(Diagnostic::error("parse.bad_light", *ms)),
                    };
                    let v = bind(m, a, *cs, &[], if color.is_some() { &["pulse"] } else { &[] })?;
                    let pulse = if color.is_some() { const_bool(&v[0], false, "pulse")? } else { false };
                    Ok(StmtKind::Light { color, pulse })
                }
                _ => Err(unknown_member(head, chain.get(1).unwrap_or(&chain[0]))),
            },
            "timer" | "gyro" => match chain {
                [_, Seg::Call(a, cs), Seg::Name(m, _), Seg::Call(b, cs2)] if m == "reset" => {
                    bind(m, b, *cs2, &[], &[])?;
                    let n = port_arg(head, a, *cs)?;
                    if head == "timer" {
                        Ok(StmtKind::TimerReset { timer: n })
                    } else {
                        Ok(StmtKind::GyroReset { port: n })
                    }
                }
                _ => Err(unknown_member(head, chain.get(2).or(chain.get(1)).unwrap_or(&chain[0]))),
            },
            _ => match chain {
                [Seg::Name(v, _), Seg::Name(m, _), Seg::Call(a, cs)] if m == "append" => {
                    let vals = bind(m, a, *cs, &["value"], &[])?;
                    Ok(StmtKind::Append { var: v.clone(), value: vals[0].clone().unwrap() })
                }
                [Seg::Name(f, _), Seg::Call(a, _)] if !OBJECTS.contains(&f.as_str()) && MathFunc::from_name(f).is_none() && f != "len" => {
                    if let Some(n) = a.iter().find_map(|x| x.name.clone()) {
                        return Err(Diagnostic::error("parse.unknown_named_arg", n.1).arg("name", f).arg("arg", n.0));
                    }
                    Ok(StmtKind::Call { name: f.clone(), args: a.iter().map(|x| x.value.clone()).collect() })
                }
                _ => {
                    // a value used as a statement?
                    if self.chain_expr(chain).is_ok() {
                        Err(Diagnostic::error("parse.not_a_statement", span))
                    } else {
                        Err(Diagnostic::error("parse.unknown_statement", span).arg("found", head))
                    }
                }
            },
        }
    }

    fn motor_action(&mut self, method: &str, args: &[Arg], cs: Span, ms: Span) -> PResult<MotorAction> {
        Ok(match method {
            "on" => {
                let v = bind(method, args, cs, &["power"], &[])?;
                MotorAction::On { power: v[0].clone().unwrap() }
            }
            "raw" => {
                let v = bind(method, args, cs, &["power"], &[])?;
                MotorAction::Raw { power: v[0].clone().unwrap() }
            }
            "on_for_degrees" | "on_for_rotations" | "on_for_seconds" => {
                let unit = unit_of(method);
                let v = bind(method, args, cs, &["power", unit_param(unit)], &["brake"])?;
                MotorAction::OnFor {
                    power: v[0].clone().unwrap(),
                    amount: v[1].clone().unwrap(),
                    unit,
                    brake: const_bool(&v[2], true, "brake")?,
                }
            }
            "off" => {
                bind(method, args, cs, &[], &[])?;
                MotorAction::Off { brake: true }
            }
            "coast" => {
                bind(method, args, cs, &[], &[])?;
                MotorAction::Off { brake: false }
            }
            "reset" => {
                bind(method, args, cs, &[], &[])?;
                MotorAction::ResetRotation
            }
            _ => return Err(Diagnostic::error("parse.unknown_member", ms).arg("object", "motor").arg("member", method)),
        })
    }

    fn chain_expr(&self, chain: &[Seg]) -> PResult<ExprKind> {
        let head = match &chain[0] {
            Seg::Name(n, _) => n.as_str(),
            _ => unreachable!(),
        };
        let bad = |seg: &Seg| {
            let m = match seg {
                Seg::Name(n, _) => n.clone(),
                Seg::Call(..) => "(...)".into(),
                Seg::Index(..) => "[...]".into(),
            };
            Diagnostic::error("parse.unknown_member", seg.span()).arg("object", head).arg("member", m)
        };
        let sensor = |s: SensorRead| Ok(ExprKind::Sensor(s));
        match head {
            "touch" | "color" | "ultrasonic" | "gyro" | "infrared" => match chain {
                [_, Seg::Call(a, cs), Seg::Name(m, ms)] => {
                    let p = port_arg(head, a, *cs)?;
                    match (head, m.as_str()) {
                        ("touch", "pressed") => sensor(SensorRead::Touch(p)),
                        ("color", "color") => sensor(SensorRead::Color(p, ColorMode::Color)),
                        ("color", "reflected") => sensor(SensorRead::Color(p, ColorMode::Reflected)),
                        ("color", "ambient") => sensor(SensorRead::Color(p, ColorMode::Ambient)),
                        ("ultrasonic", "cm") => sensor(SensorRead::Ultrasonic(p, UltrasonicMode::Cm)),
                        ("ultrasonic", "inches") => sensor(SensorRead::Ultrasonic(p, UltrasonicMode::Inches)),
                        ("gyro", "angle") => sensor(SensorRead::Gyro(p, GyroMode::Angle)),
                        ("gyro", "rate") => sensor(SensorRead::Gyro(p, GyroMode::Rate)),
                        ("infrared", "proximity") => sensor(SensorRead::InfraredProximity(p)),
                        _ => Err(Diagnostic::error("parse.unknown_member", *ms).arg("object", head).arg("member", m)),
                    }
                }
                _ => Err(bad(chain.get(2).or(chain.get(1)).unwrap_or(&chain[0]))),
            },
            "button" => match chain {
                [_, Seg::Name(m, ms)] => {
                    if m == "id" {
                        sensor(SensorRead::ButtonId)
                    } else {
                        match Button::from_name(m) {
                            Some(b) => sensor(SensorRead::Button(b)),
                            None => Err(Diagnostic::error("parse.unknown_member", *ms).arg("object", head).arg("member", m)),
                        }
                    }
                }
                _ => Err(bad(chain.get(1).unwrap_or(&chain[0]))),
            },
            "timer" => match chain {
                [_, Seg::Call(a, cs)] => sensor(SensorRead::Timer(port_arg(head, a, *cs)?)),
                _ => Err(bad(chain.get(2).or(chain.get(1)).unwrap_or(&chain[0]))),
            },
            "motor" | "medium" => match chain {
                [_, Seg::Name(p, ps), Seg::Name(m, ms)] => {
                    let port = motor_port(p, *ps)?;
                    let r = match m.as_str() {
                        "degrees" => MotorReading::Degrees,
                        "rotations" => MotorReading::Rotations,
                        "speed" => MotorReading::Speed,
                        _ => return Err(Diagnostic::error("parse.unknown_member", *ms).arg("object", head).arg("member", m)),
                    };
                    sensor(SensorRead::Motor(port, r))
                }
                _ => Err(bad(chain.get(2).or(chain.get(1)).unwrap_or(&chain[0]))),
            },
            "len" => match chain {
                [_, Seg::Call(a, cs)] => match a.as_slice() {
                    [Arg { name: None, value: Expr { kind: ExprKind::Var(v), .. } }] => Ok(ExprKind::Length { var: v.clone() }),
                    _ => Err(Diagnostic::error("parse.arg_count", *cs).arg("name", "len").arg("expected", 1).arg("found", a.len())),
                },
                _ => Err(bad(&chain[0])),
            },
            "tank" | "steer" | "screen" | "sound" | "light" => Err(bad(chain.get(1).unwrap_or(&chain[0]))),
            _ => {
                if let Some(f) = MathFunc::from_name(head) {
                    return match chain {
                        [_, Seg::Call(a, cs)] => {
                            if a.len() != f.arity() {
                                return Err(Diagnostic::error("parse.arg_count", *cs)
                                    .arg("name", head)
                                    .arg("expected", f.arity())
                                    .arg("found", a.len()));
                            }
                            if let Some(n) = a.iter().find_map(|x| x.name.clone()) {
                                return Err(Diagnostic::error("parse.unknown_named_arg", n.1).arg("name", head).arg("arg", n.0));
                            }
                            Ok(ExprKind::Func { func: f, args: a.iter().map(|x| x.value.clone()).collect() })
                        }
                        _ => Err(bad(chain.get(1).unwrap_or(&chain[0]))),
                    };
                }
                match chain {
                    [Seg::Name(v, _)] => Ok(ExprKind::Var(v.clone())),
                    [Seg::Name(v, _), Seg::Index(i, _)] => Ok(ExprKind::Index { var: v.clone(), index: i.clone() }),
                    [Seg::Name(_, s), ..] if chain.len() == 1 => Err(Diagnostic::error("parse.unknown_name", *s).arg("name", head)),
                    _ => Err(bad(&chain[1])),
                }
            }
        }
    }

    // ------------------------------------------------------------------ expressions

    pub fn expr(&mut self) -> PResult<Expr> {
        self.or_expr()
    }

    fn bin(op: BinOp, l: Expr, r: Expr) -> Expr {
        let span = l.span.to(r.span);
        Expr { id: BlockId(0), span, kind: ExprKind::Binary { op, lhs: Box::new(l), rhs: Box::new(r) } }
    }

    fn or_expr(&mut self) -> PResult<Expr> {
        let mut l = self.and_expr()?;
        while self.is_name("or") {
            self.bump();
            let r = self.and_expr()?;
            l = Self::bin(BinOp::Or, l, r);
        }
        Ok(l)
    }
    fn and_expr(&mut self) -> PResult<Expr> {
        let mut l = self.not_expr()?;
        while self.is_name("and") {
            self.bump();
            let r = self.not_expr()?;
            l = Self::bin(BinOp::And, l, r);
        }
        Ok(l)
    }
    fn not_expr(&mut self) -> PResult<Expr> {
        if self.is_name("not") {
            let sp = self.bump().span;
            let a = self.not_expr()?;
            let span = sp.to(a.span);
            return Ok(Expr { id: BlockId(0), span, kind: ExprKind::Unary { op: UnOp::Not, arg: Box::new(a) } });
        }
        self.cmp_expr()
    }
    fn cmp_expr(&mut self) -> PResult<Expr> {
        let l = self.sum_expr()?;
        let op = match self.peek() {
            Tok::Op("<") => BinOp::Lt,
            Tok::Op("<=") => BinOp::Le,
            Tok::Op(">") => BinOp::Gt,
            Tok::Op(">=") => BinOp::Ge,
            Tok::Op("==") => BinOp::Eq,
            Tok::Op("!=") => BinOp::Ne,
            _ => return Ok(l),
        };
        self.bump();
        let r = self.sum_expr()?;
        Ok(Self::bin(op, l, r))
    }
    fn sum_expr(&mut self) -> PResult<Expr> {
        let mut l = self.term_expr()?;
        loop {
            let op = match self.peek() {
                Tok::Op("+") => BinOp::Add,
                Tok::Op("-") => BinOp::Sub,
                _ => return Ok(l),
            };
            self.bump();
            let r = self.term_expr()?;
            l = Self::bin(op, l, r);
        }
    }
    fn term_expr(&mut self) -> PResult<Expr> {
        let mut l = self.unary_expr()?;
        loop {
            let op = match self.peek() {
                Tok::Op("*") => BinOp::Mul,
                Tok::Op("/") => BinOp::Div,
                Tok::Op("%") => BinOp::Mod,
                _ => return Ok(l),
            };
            self.bump();
            let r = self.unary_expr()?;
            l = Self::bin(op, l, r);
        }
    }
    fn unary_expr(&mut self) -> PResult<Expr> {
        if self.is_op("-") {
            let sp = self.bump().span;
            // `-3` is a negative literal unless it is the base of `**`
            if let Tok::Number(v, _) = self.peek().clone() {
                if !matches!(self.peek_at(1), Tok::Op("**")) {
                    let ns = self.bump().span;
                    return Ok(Expr { id: BlockId(0), span: sp.to(ns), kind: ExprKind::Number(-v) });
                }
            }
            let a = self.unary_expr()?;
            let span = sp.to(a.span);
            return Ok(Expr { id: BlockId(0), span, kind: ExprKind::Unary { op: UnOp::Neg, arg: Box::new(a) } });
        }
        self.pow_expr()
    }
    fn pow_expr(&mut self) -> PResult<Expr> {
        let base = self.atom()?;
        if self.is_op("**") {
            self.bump();
            let e = self.unary_expr()?;
            return Ok(Self::bin(BinOp::Pow, base, e));
        }
        Ok(base)
    }
    fn atom(&mut self) -> PResult<Expr> {
        let sp = self.span();
        let mk = |kind: ExprKind, span: Span| Expr { id: BlockId(0), span, kind };
        match self.peek().clone() {
            Tok::Number(v, _) => {
                self.bump();
                Ok(mk(ExprKind::Number(v), sp))
            }
            Tok::Str(s) => {
                self.bump();
                Ok(mk(ExprKind::Text(s), sp))
            }
            Tok::Op("(") => {
                self.bump();
                let e = self.expr()?;
                self.expect_op(")")?;
                Ok(e)
            }
            Tok::Name(n) if n == "True" || n == "true" => {
                self.bump();
                Ok(mk(ExprKind::Bool(true), sp))
            }
            Tok::Name(n) if n == "False" || n == "false" => {
                self.bump();
                Ok(mk(ExprKind::Bool(false), sp))
            }
            Tok::Name(_) => {
                let chain = self.chain()?;
                let end = chain.last().unwrap().span();
                let kind = self.chain_expr(&chain)?;
                Ok(mk(kind, sp.to(end)))
            }
            _ => Err(self.expected("value / 值")),
        }
    }
}

// ------------------------------------------------------------------ helpers

fn motor_port(p: &str, span: Span) -> PResult<MotorPort> {
    let mut cs = p.chars();
    match (cs.next(), cs.next()) {
        (Some(c), None) => MotorPort::from_letter(c).ok_or_else(|| Diagnostic::error("parse.bad_port", span).arg("port", p)),
        _ => Err(Diagnostic::error("parse.bad_port", span).arg("port", p)),
    }
}

fn motor_pair(p: &str, span: Span) -> PResult<(MotorPort, MotorPort)> {
    let cs: Vec<char> = p.chars().collect();
    if cs.len() != 2 {
        return Err(Diagnostic::error("parse.bad_pair", span));
    }
    let a = MotorPort::from_letter(cs[0]).ok_or_else(|| Diagnostic::error("parse.bad_port", span).arg("port", p))?;
    let b = MotorPort::from_letter(cs[1]).ok_or_else(|| Diagnostic::error("parse.bad_port", span).arg("port", p))?;
    if a == b {
        return Err(Diagnostic::error("parse.bad_pair", span));
    }
    Ok((a, b))
}

fn port_arg(name: &str, args: &[Arg], cs: Span) -> PResult<u8> {
    if args.len() != 1 || args[0].name.is_some() {
        return Err(Diagnostic::error("parse.arg_count", cs).arg("name", name).arg("expected", 1).arg("found", args.len()));
    }
    match args[0].value.as_number() {
        Some(v) if v.fract() == 0.0 && (0.0..=255.0).contains(&v) => Ok(v as u8),
        _ => Err(Diagnostic::error("parse.const_required", args[0].value.span).arg("what", "what.port")),
    }
}

fn unit_of(method: &str) -> Unit {
    match method {
        "on_for_degrees" => Unit::Degrees,
        "on_for_rotations" => Unit::Rotations,
        _ => Unit::Seconds,
    }
}

fn unit_param(u: Unit) -> &'static str {
    match u {
        Unit::Degrees => "degrees",
        Unit::Rotations => "rotations",
        Unit::Seconds => "seconds",
    }
}

/// Binds positional + named arguments to `required` then `optional` parameter names.
fn bind(fname: &str, args: &[Arg], cs: Span, required: &[&str], optional: &[&str]) -> PResult<Vec<Option<Expr>>> {
    let all: Vec<&str> = required.iter().chain(optional.iter()).copied().collect();
    let mut out: Vec<Option<Expr>> = vec![None; all.len()];
    let mut positional = 0;
    for a in args {
        match &a.name {
            None => {
                if positional >= all.len() {
                    return Err(Diagnostic::error("parse.arg_count", cs)
                        .arg("name", fname)
                        .arg("expected", required.len())
                        .arg("found", args.len()));
                }
                out[positional] = Some(a.value.clone());
                positional += 1;
            }
            Some((n, ns)) => match all.iter().position(|x| x == n) {
                Some(i) if out[i].is_none() => out[i] = Some(a.value.clone()),
                _ => return Err(Diagnostic::error("parse.unknown_named_arg", *ns).arg("name", fname).arg("arg", n)),
            },
        }
    }
    if out[..required.len()].iter().any(|o| o.is_none()) {
        return Err(Diagnostic::error("parse.arg_count", cs).arg("name", fname).arg("expected", required.len()).arg("found", args.len()));
    }
    Ok(out)
}

fn const_bool(e: &Option<Expr>, default: bool, what: &str) -> PResult<bool> {
    match e {
        None => Ok(default),
        Some(Expr { kind: ExprKind::Bool(b), .. }) => Ok(*b),
        Some(x) => Err(Diagnostic::error("parse.const_required", x.span).arg("what", what)),
    }
}

fn const_int(e: &Option<Expr>, default: i64, what: &str) -> PResult<i64> {
    match e {
        None => Ok(default),
        Some(x) => match x.as_number() {
            Some(v) if v.fract() == 0.0 => Ok(v as i64),
            _ => Err(Diagnostic::error("parse.const_required", x.span).arg("what", what)),
        },
    }
}
