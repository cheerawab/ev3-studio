//! EV3-G "Math – Advanced" equations: parser, printer and evaluator.
//!
//! Letters `a b c d` are the block inputs `X Y C D`. Supported (seen in the mindpile
//! `advancedmath` sample): `+ - * / % ^`, unary minus, parentheses and the functions
//! `floor ceil round abs log ln sin cos tan asin acos atan sqrt` (trigonometry in degrees,
//! like the firmware `MATH` opcode).
//!
//! The printer is conservative: powers and negations are always parenthesised, so the
//! printed text parses back to exactly the same tree. A negative literal prints as `(-3)`,
//! a negation of a literal as `(-(3))` (same convention as the text language).

use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EqOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
}

impl EqOp {
    fn symbol(self) -> char {
        match self {
            EqOp::Add => '+',
            EqOp::Sub => '-',
            EqOp::Mul => '*',
            EqOp::Div => '/',
            EqOp::Mod => '%',
            EqOp::Pow => '^',
        }
    }
}

/// Functions understood by the Math Advanced block.
pub const FUNCS: [&str; 13] = [
    "floor", "ceil", "round", "abs", "log", "ln", "sin", "cos", "tan", "asin", "acos", "atan",
    "sqrt",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Eq {
    Num(f64),
    /// Input 0..3 = letter a..d = terminal X, Y, C, D.
    Input(usize),
    Neg(Box<Eq>),
    Bin(EqOp, Box<Eq>, Box<Eq>),
    Func(&'static str, Box<Eq>),
}

pub const LETTERS: [char; 4] = ['a', 'b', 'c', 'd'];
pub const INPUT_TERMS: [&str; 4] = ["X", "Y", "C", "D"];

impl Eq {
    pub fn bin(op: EqOp, l: Eq, r: Eq) -> Eq {
        Eq::Bin(op, Box::new(l), Box::new(r))
    }
    /// Inputs used by the equation.
    pub fn inputs(&self) -> [bool; 4] {
        let mut used = [false; 4];
        self.walk(&mut |e| {
            if let Eq::Input(i) = e {
                used[*i] = true;
            }
        });
        used
    }
    fn walk(&self, f: &mut dyn FnMut(&Eq)) {
        f(self);
        match self {
            Eq::Neg(a) | Eq::Func(_, a) => a.walk(f),
            Eq::Bin(_, l, r) => {
                l.walk(f);
                r.walk(f)
            }
            _ => {}
        }
    }
}

/// Number text used in equations and ConfiguredValue attributes (no exponent notation).
pub fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    if v == v.trunc() && v.abs() < 1e15 {
        let i = v as i64;
        return format!("{i}");
    }
    let s = format!("{v}");
    if s.contains('e') {
        // Rust never prints exponents for f64 Display, but be safe.
        return format!("{v:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string();
    }
    s
}

fn prec(e: &Eq) -> u8 {
    match e {
        Eq::Bin(EqOp::Add | EqOp::Sub, ..) => 1,
        Eq::Bin(EqOp::Mul | EqOp::Div | EqOp::Mod, ..) => 2,
        _ => 9, // atoms; powers and negations are always wrapped in parentheses
    }
}

/// Prints without needing extra parentheses (negative numbers print as `(-3)`).
fn is_atom(e: &Eq) -> bool {
    matches!(e, Eq::Input(_) | Eq::Func(..) | Eq::Num(_))
}

pub fn print(e: &Eq) -> String {
    let mut s = String::new();
    print_into(e, &mut s);
    s
}

fn print_into(e: &Eq, out: &mut String) {
    match e {
        Eq::Num(v) => {
            if *v < 0.0 {
                let _ = write!(out, "(-{})", fmt_num(-v));
            } else {
                out.push_str(&fmt_num(*v));
            }
        }
        Eq::Input(i) => out.push(LETTERS[*i]),
        Eq::Neg(a) => {
            out.push_str("(-");
            if is_atom(a) && !matches!(**a, Eq::Num(_)) {
                print_into(a, out);
            } else {
                out.push('(');
                print_into(a, out);
                out.push(')');
            }
            out.push(')');
        }
        Eq::Func(f, a) => {
            out.push_str(f);
            out.push('(');
            print_into(a, out);
            out.push(')');
        }
        Eq::Bin(EqOp::Pow, l, r) => {
            out.push('(');
            wrap(l, !is_atom(l), out);
            out.push('^');
            wrap(r, !is_atom(r), out);
            out.push(')');
        }
        Eq::Bin(op, l, r) => {
            let p = prec(e);
            wrap(l, prec(l) < p, out);
            out.push(op.symbol());
            wrap(r, prec(r) <= p, out);
        }
    }
}

fn wrap(e: &Eq, paren: bool, out: &mut String) {
    if paren {
        out.push('(');
        print_into(e, out);
        out.push(')');
    } else {
        print_into(e, out);
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Op(char),
    LParen,
    RParen,
}

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit()
            || (c == '.' && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let st = i;
            while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '.') {
                i += 1;
            }
            let t: String = cs[st..i].iter().collect();
            out.push(Tok::Num(
                t.parse::<f64>().map_err(|_| format!("bad number `{t}`"))?,
            ));
        } else if c.is_ascii_alphabetic() {
            let st = i;
            while i < cs.len() && cs[i].is_ascii_alphanumeric() {
                i += 1;
            }
            out.push(Tok::Ident(
                cs[st..i].iter().collect::<String>().to_ascii_lowercase(),
            ));
        } else if "+-*/%^".contains(c) {
            out.push(Tok::Op(c));
            i += 1;
        } else if c == '(' {
            out.push(Tok::LParen);
            i += 1;
        } else if c == ')' {
            out.push(Tok::RParen);
            i += 1;
        } else {
            return Err(format!("unexpected character `{c}`"));
        }
    }
    Ok(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.t.get(self.i).cloned();
        self.i += 1;
        t
    }
    fn expr(&mut self) -> Result<Eq, String> {
        let mut l = self.term()?;
        while let Some(Tok::Op(c @ ('+' | '-'))) = self.peek().cloned() {
            self.i += 1;
            let r = self.term()?;
            l = Eq::bin(if c == '+' { EqOp::Add } else { EqOp::Sub }, l, r);
        }
        Ok(l)
    }
    fn term(&mut self) -> Result<Eq, String> {
        let mut l = self.unary()?;
        while let Some(Tok::Op(c @ ('*' | '/' | '%'))) = self.peek().cloned() {
            self.i += 1;
            let r = self.unary()?;
            let op = match c {
                '*' => EqOp::Mul,
                '/' => EqOp::Div,
                _ => EqOp::Mod,
            };
            l = Eq::bin(op, l, r);
        }
        Ok(l)
    }
    fn unary(&mut self) -> Result<Eq, String> {
        if let Some(Tok::Op('-')) = self.peek() {
            self.i += 1;
            if let Some(Tok::Num(v)) = self.peek().cloned() {
                if !matches!(self.t.get(self.i + 1), Some(Tok::Op('^'))) {
                    self.i += 1;
                    return Ok(Eq::Num(-v));
                }
            }
            let a = self.unary()?;
            return Ok(Eq::Neg(Box::new(a)));
        }
        if let Some(Tok::Op('+')) = self.peek() {
            self.i += 1;
            return self.unary();
        }
        self.power()
    }
    fn power(&mut self) -> Result<Eq, String> {
        let base = self.atom()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.i += 1;
            let e = self.unary()?;
            return Ok(Eq::bin(EqOp::Pow, base, e));
        }
        Ok(base)
    }
    fn atom(&mut self) -> Result<Eq, String> {
        match self.next() {
            Some(Tok::Num(v)) => Ok(Eq::Num(v)),
            Some(Tok::LParen) => {
                let e = self.expr()?;
                match self.next() {
                    Some(Tok::RParen) => Ok(e),
                    _ => Err("missing `)`".into()),
                }
            }
            Some(Tok::Ident(name)) => {
                if name.len() == 1 {
                    if let Some(i) = LETTERS.iter().position(|c| name.starts_with(*c)) {
                        return Ok(Eq::Input(i));
                    }
                }
                let Some(f) = FUNCS.iter().find(|f| **f == name) else {
                    return Err(format!("unknown name `{name}`"));
                };
                match self.next() {
                    Some(Tok::LParen) => {}
                    _ => return Err(format!("`(` expected after `{name}`")),
                }
                let a = self.expr()?;
                match self.next() {
                    Some(Tok::RParen) => Ok(Eq::Func(f, Box::new(a))),
                    _ => Err("missing `)`".into()),
                }
            }
            Some(t) => Err(format!("unexpected {t:?}")),
            None => Err("unexpected end of equation".into()),
        }
    }
}

/// Parses a Math Advanced equation.
pub fn parse(s: &str) -> Result<Eq, String> {
    let t = lex(s)?;
    if t.is_empty() {
        return Err("empty equation".into());
    }
    let mut p = P { t, i: 0 };
    let e = p.expr()?;
    if p.i != p.t.len() {
        return Err(format!("unexpected {:?}", p.t[p.i]));
    }
    Ok(e)
}

/// Evaluates an equation (f64; trigonometry in degrees like the brick firmware).
pub fn eval(e: &Eq, inputs: [f64; 4]) -> f64 {
    match e {
        Eq::Num(v) => *v,
        Eq::Input(i) => inputs[*i],
        Eq::Neg(a) => -eval(a, inputs),
        Eq::Bin(op, l, r) => {
            let (a, b) = (eval(l, inputs), eval(r, inputs));
            match op {
                EqOp::Add => a + b,
                EqOp::Sub => a - b,
                EqOp::Mul => a * b,
                EqOp::Div => a / b,
                EqOp::Mod => a % b,
                EqOp::Pow => a.powf(b),
            }
        }
        Eq::Func(f, a) => {
            let x = eval(a, inputs);
            let d = std::f64::consts::PI / 180.0;
            match *f {
                "floor" => x.floor(),
                "ceil" => x.ceil(),
                "round" => x.round(),
                "abs" => x.abs(),
                "log" => x.log10(),
                "ln" => x.ln(),
                "sin" => (x * d).sin(),
                "cos" => (x * d).cos(),
                "tan" => (x * d).tan(),
                "asin" => x.asin() / d,
                "acos" => x.acos() / d,
                "atan" => x.atan() / d,
                "sqrt" => x.sqrt(),
                _ => f64::NAN,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_mindpile_sample() {
        let s = "a+b-c*d+a%b+a^b+(-b)+floor(a)+ceil(a)+round(a)+abs(a)+log(a)+ln(a)+sin(a)+cos(a)+tan(a)+asin(a)+acos(a)+atan(a)+sqrt(a)";
        let e = parse(s).unwrap();
        assert_eq!(e.inputs(), [true, true, true, true]);
        let v = eval(&e, [1.0, 1.0, 0.0, 0.0]);
        assert!(v.is_finite());
    }

    #[test]
    fn print_parse_round_trip() {
        for s in [
            "a+b*c",
            "(a+b)*c",
            "a-(b-c)",
            "a/(b*c)",
            "(a^b)",
            "(2^(3^2))",
            "((-3)^2)",
            "(-3)",
            "(-(3))",
            "(-a)",
            "(-(a+b))",
            "abs(a-b)+(-2.5)*c",
            "a%(2^c)",
            "ceil((abs(a)-1.5)/300)",
        ] {
            let e = parse(s).unwrap();
            let p = print(&e);
            assert_eq!(parse(&p).unwrap(), e, "{s} -> {p}");
        }
        assert_eq!(print(&parse("a-(b-c)").unwrap()), "a-(b-c)");
        assert_eq!(print(&parse("a+b+c").unwrap()), "a+b+c");
        assert_eq!(print(&parse("-3").unwrap()), "(-3)");
        assert_eq!(
            parse("-3^2").unwrap(),
            Eq::Neg(Box::new(Eq::bin(EqOp::Pow, Eq::Num(3.0), Eq::Num(2.0))))
        );
    }

    #[test]
    fn rejects_bad_equations() {
        for s in ["", "a+", "e", "foo(a)", "a)", "(a", "a$b"] {
            assert!(parse(s).is_err(), "{s}");
        }
    }

    #[test]
    fn numbers() {
        assert_eq!(fmt_num(5.0), "5");
        assert_eq!(fmt_num(-0.0), "0");
        assert_eq!(fmt_num(0.1), "0.1");
        assert_eq!(fmt_num(-2.5), "-2.5");
        assert_eq!(fmt_num(311.127), "311.127");
    }

    #[test]
    fn trig_is_in_degrees() {
        let e = parse("sin(a)").unwrap();
        assert!((eval(&e, [30.0, 0.0, 0.0, 0.0]) - 0.5).abs() < 1e-9);
    }
}
