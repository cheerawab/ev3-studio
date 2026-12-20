//! Program model types. Structured (Scratch-like), not a wire graph.

use serde::{Deserialize, Serialize};

/// Stable id of a block (statement or expression). Assigned by [`Program::renumber`]
/// in traversal order; the GUI keeps ids stable while editing blocks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BlockId(pub u32);

/// Source location (byte offsets into the text, 1-based line/column of `start`).
/// All zero when the node did not come from text (e.g. created in the block editor).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub line: u32,
    pub col: u32,
}

impl Span {
    pub fn new(start: u32, end: u32, line: u32, col: u32) -> Self {
        Span { start, end, line, col }
    }
    pub fn to(self, other: Span) -> Span {
        Span { start: self.start, end: other.end.max(self.end), line: self.line, col: self.col }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Type {
    Number,
    Bool,
    Text,
    NumberArray,
}

impl Type {
    pub fn keyword(self) -> &'static str {
        match self {
            Type::Number => "number",
            Type::Bool => "bool",
            Type::Text => "text",
            Type::NumberArray => "array",
        }
    }
}

/// Literal initial value of a global variable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Literal {
    Number(f64),
    Bool(bool),
    Text(String),
    NumberArray(Vec<f64>),
}

impl Literal {
    pub fn ty(&self) -> Type {
        match self {
            Literal::Number(_) => Type::Number,
            Literal::Bool(_) => Type::Bool,
            Literal::Text(_) => Type::Text,
            Literal::NumberArray(_) => Type::NumberArray,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Program {
    pub name: String,
    /// Global variables. Initialised before any thread starts.
    pub vars: Vec<VarDecl>,
    /// Pictures made in the drawing pad (`image logo = "30x20:..."`), drawn by `screen.image`.
    #[serde(default)]
    pub images: Vec<ImageDecl>,
    /// User-defined blocks ("My Blocks"). No return values (results go through variables).
    pub functions: Vec<Function>,
    /// `threads[0]` is the main thread (top-level statements); the others are `thread:`
    /// blocks (extra Start blocks in EV3-G) that run in parallel from program start.
    pub threads: Vec<Thread>,
    /// Comments after the last item of the file.
    #[serde(default)]
    pub trailing_comments: Vec<String>,
}

impl Default for Program {
    fn default() -> Self {
        Program {
            name: "Program".into(),
            vars: vec![],
            images: vec![],
            functions: vec![],
            threads: vec![Thread::default()],
            trailing_comments: vec![],
        }
    }
}

/// A black and white picture (one pixel = one screen pixel). `data` is the run lengths of the
/// pixels row by row, white first, written as `5,3,2` (5 white, 3 black, 2 white ...); the runs
/// add up to `width * height`. Text form: `image logo = "30x20:5,3,2"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageDecl {
    pub id: BlockId,
    pub span: Span,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub data: String,
    #[serde(default)]
    pub comments: Vec<String>,
}

pub const MAX_IMAGE_W: u32 = 178;
pub const MAX_IMAGE_H: u32 = 128;

impl ImageDecl {
    /// The runs of `data`; None when it is not a list of numbers.
    pub fn runs(&self) -> Option<Vec<u32>> {
        if self.data.is_empty() {
            return Some(vec![]);
        }
        self.data.split(',').map(|r| r.trim().parse::<u32>().ok()).collect()
    }

    /// Black pixels as `width * height` booleans, row by row. None if the data does not fit.
    pub fn pixels(&self) -> Option<Vec<bool>> {
        let total = (self.width as usize).checked_mul(self.height as usize)?;
        let mut out = Vec::with_capacity(total);
        let mut black = false;
        for r in self.runs()? {
            if out.len() + r as usize > total {
                return None;
            }
            out.extend(std::iter::repeat_n(black, r as usize));
            black = !black;
        }
        if out.len() != total {
            return None;
        }
        Some(out)
    }

    /// Run-length data of `width * height` pixels.
    pub fn encode(pixels: &[bool]) -> String {
        let mut runs: Vec<String> = vec![];
        let mut black = false;
        let mut n = 0usize;
        for &p in pixels {
            if p == black {
                n += 1;
            } else {
                runs.push(n.to_string());
                black = p;
                n = 1;
            }
        }
        runs.push(n.to_string());
        runs.join(",")
    }

    /// `30x20:5,3,2` (the text form's string).
    pub fn literal(&self) -> String {
        format!("{}x{}:{}", self.width, self.height, self.data)
    }

    /// Reads `30x20:5,3,2`.
    pub fn from_literal(name: &str, s: &str) -> Option<ImageDecl> {
        let (size, data) = s.split_once(':')?;
        let (w, h) = size.split_once('x')?;
        Some(ImageDecl {
            id: BlockId(0),
            span: Span::default(),
            name: name.to_string(),
            width: w.trim().parse().ok()?,
            height: h.trim().parse().ok()?,
            data: data.trim().to_string(),
            comments: vec![],
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VarDecl {
    pub id: BlockId,
    pub span: Span,
    pub name: String,
    pub init: Literal,
    /// Comment lines directly above the declaration.
    #[serde(default)]
    pub comments: Vec<String>,
}

impl VarDecl {
    pub fn ty(&self) -> Type {
        self.init.ty()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub ty: Type,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Function {
    pub id: BlockId,
    pub span: Span,
    pub name: String,
    pub params: Vec<Param>,
    pub body: Vec<Stmt>,
    #[serde(default)]
    pub comments: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub id: BlockId,
    pub span: Span,
    pub body: Vec<Stmt>,
    #[serde(default)]
    pub comments: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stmt {
    pub id: BlockId,
    pub span: Span,
    pub kind: StmtKind,
}

impl Stmt {
    pub fn new(kind: StmtKind) -> Self {
        Stmt { id: BlockId(0), span: Span::default(), kind }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StmtKind {
    /// `# text` on its own line (EV3-G comment block).
    Comment(String),
    /// `name = value`
    Set { var: String, value: Expr },
    /// `name[index] = value`
    SetIndex { var: String, index: Expr, value: Expr },
    /// `name.append(value)`
    Append { var: String, value: Expr },
    /// `if/elif/else` (an `elif` is an `If` as the only statement of `else_body`).
    If { cond: Expr, then_body: Vec<Stmt>, else_body: Vec<Stmt> },
    /// `repeat N:`
    Repeat { count: Expr, body: Vec<Stmt> },
    /// `forever:`
    Forever { body: Vec<Stmt> },
    /// `while cond:` (checked before every iteration)
    While { cond: Expr, body: Vec<Stmt> },
    /// `repeat until cond:` (checked before every iteration, stops when `cond` is true)
    RepeatUntil { cond: Expr, body: Vec<Stmt> },
    /// `break` – leave the innermost loop (EV3-G Loop Interrupt).
    Break,
    /// `wait 0.5` / `wait until cond`
    Wait(Wait),
    Motor(MotorCmd),
    Move(MoveCmd),
    Screen(ScreenCmd),
    Sound(SoundCmd),
    /// `light.green()`, `light.red(pulse=True)`, `light.off()`
    Light { color: Option<LightColor>, pulse: bool },
    /// `timer(1).reset()`
    TimerReset { timer: u8 },
    /// `gyro(2).reset()`
    GyroReset { port: u8 },
    /// Call of a user-defined block.
    Call { name: String, args: Vec<Expr> },
    /// `stop` – end the whole program.
    Stop,
    /// EV3-G block that has no IR equivalent; the original XML is kept for export.
    Unsupported { target: String, xml: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Wait {
    Seconds(Expr),
    Until(Expr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MotorPort {
    A,
    B,
    C,
    D,
}

impl MotorPort {
    pub const ALL: [MotorPort; 4] = [MotorPort::A, MotorPort::B, MotorPort::C, MotorPort::D];
    pub fn index(self) -> u8 {
        self as u8
    }
    pub fn letter(self) -> char {
        (b'A' + self as u8) as char
    }
    pub fn from_letter(c: char) -> Option<Self> {
        match c.to_ascii_uppercase() {
            'A' => Some(MotorPort::A),
            'B' => Some(MotorPort::B),
            'C' => Some(MotorPort::C),
            'D' => Some(MotorPort::D),
            _ => None,
        }
    }
    /// Firmware output bit (A=1, B=2, C=4, D=8).
    pub fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MotorKind {
    Large,
    Medium,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Unit {
    Degrees,
    Rotations,
    Seconds,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotorCmd {
    pub kind: MotorKind,
    pub port: MotorPort,
    pub action: MotorAction,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MotorAction {
    /// Speed-regulated on, -100..100 (`motor.B.on(50)`).
    On { power: Expr },
    /// Unregulated power, -100..100 (`motor.B.raw(30)`, EV3-G "Unregulated Motor").
    Raw { power: Expr },
    /// `on_for_degrees / on_for_rotations / on_for_seconds`; waits until done.
    OnFor { power: Expr, amount: Expr, unit: Unit, brake: bool },
    /// `off()` (brake) / `coast()`.
    Off { brake: bool },
    /// `reset()` – rotation sensor to 0.
    ResetRotation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MoveStyle {
    Tank,
    Steer,
}

/// Two large motors together (EV3-G Move Tank / Move Steering).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveCmd {
    pub style: MoveStyle,
    pub left: MotorPort,
    pub right: MotorPort,
    pub action: MoveAction,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MoveAction {
    /// Tank: `a` = left power, `b` = right power. Steer: `a` = steering -100..100, `b` = power.
    On { a: Expr, b: Expr },
    OnFor { a: Expr, b: Expr, amount: Expr, unit: Unit, brake: bool },
    Off { brake: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DrawStyle {
    /// Draw in background colour (erase).
    pub invert: bool,
    /// Filled shape (rect/circle).
    pub fill: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ScreenCmd {
    Clear,
    /// Text or number (numbers are shown without trailing zeros, max 4 decimals).
    /// `font`: 0 normal (8x9), 1 bold (8x8), 2 large (16x16).
    Text { value: Expr, x: Expr, y: Expr, font: u8, invert: bool },
    Line { x1: Expr, y1: Expr, x2: Expr, y2: Expr, invert: bool },
    Rect { x: Expr, y: Expr, w: Expr, h: Expr, style: DrawStyle },
    Circle { x: Expr, y: Expr, r: Expr, style: DrawStyle },
    Pixel { x: Expr, y: Expr, invert: bool },
    /// A picture of the drawing pad (`image name = ...`); `x`, `y` = its top-left corner.
    /// The compiler draws it as filled rectangles (see `lower`).
    Image { name: String, x: Expr, y: Expr, invert: bool },
    /// Explicit `screen.update()` (the compiler also updates automatically, see docs).
    Update,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SoundCmd {
    /// `sound.tone(freq_hz, seconds, volume=100, wait=True)`
    Tone { freq: Expr, seconds: Expr, volume: Expr, wait: bool },
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LightColor {
    Green,
    Orange,
    Red,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Expr {
    pub id: BlockId,
    pub span: Span,
    pub kind: ExprKind,
}

impl Expr {
    pub fn new(kind: ExprKind) -> Self {
        Expr { id: BlockId(0), span: Span::default(), kind }
    }
    pub fn num(v: f64) -> Self {
        Expr::new(ExprKind::Number(v))
    }
    pub fn as_number(&self) -> Option<f64> {
        match &self.kind {
            ExprKind::Number(v) => Some(*v),
            ExprKind::Unary { op: UnOp::Neg, arg } => arg.as_number().map(|v| -v),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ExprKind {
    Number(f64),
    Bool(bool),
    Text(String),
    Var(String),
    /// `arr[i]`
    Index { var: String, index: Box<Expr> },
    /// `len(arr)`
    Length { var: String },
    Unary { op: UnOp, arg: Box<Expr> },
    Binary { op: BinOp, lhs: Box<Expr>, rhs: Box<Expr> },
    Func { func: MathFunc, args: Vec<Expr> },
    Sensor(SensorRead),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::Pow => "**",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::And => "and",
            BinOp::Or => "or",
        }
    }
    /// Binding power (higher binds tighter).
    pub fn precedence(self) -> u8 {
        match self {
            BinOp::Or => 1,
            BinOp::And => 2,
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne => 4,
            BinOp::Add | BinOp::Sub => 5,
            BinOp::Mul | BinOp::Div | BinOp::Mod => 6,
            BinOp::Pow => 8,
        }
    }
    pub fn is_comparison(self) -> bool {
        matches!(self, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MathFunc {
    Abs,
    Sqrt,
    Floor,
    Ceil,
    Round,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Ln,
    Log,
    Min,
    Max,
    /// `random(lo, hi)` – integer in [lo, hi] (EV3-G Random block).
    Random,
}

impl MathFunc {
    pub const ALL: [MathFunc; 16] = [
        MathFunc::Abs,
        MathFunc::Sqrt,
        MathFunc::Floor,
        MathFunc::Ceil,
        MathFunc::Round,
        MathFunc::Sin,
        MathFunc::Cos,
        MathFunc::Tan,
        MathFunc::Asin,
        MathFunc::Acos,
        MathFunc::Atan,
        MathFunc::Ln,
        MathFunc::Log,
        MathFunc::Min,
        MathFunc::Max,
        MathFunc::Random,
    ];
    pub fn name(self) -> &'static str {
        match self {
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
            MathFunc::Min => "min",
            MathFunc::Max => "max",
            MathFunc::Random => "random",
        }
    }
    pub fn from_name(s: &str) -> Option<Self> {
        MathFunc::ALL.iter().copied().find(|f| f.name() == s)
    }
    pub fn arity(self) -> usize {
        match self {
            MathFunc::Min | MathFunc::Max | MathFunc::Random => 2,
            _ => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColorMode {
    /// Colour number 0..7 (0 none, 1 black, 2 blue, 3 green, 4 yellow, 5 red, 6 white, 7 brown).
    Color,
    /// Reflected light intensity 0..100.
    Reflected,
    /// Ambient light intensity 0..100.
    Ambient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UltrasonicMode {
    Cm,
    Inches,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GyroMode {
    Angle,
    Rate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    Center,
    Back,
    /// Any of the buttons.
    Any,
}

impl Button {
    pub const ALL: [Button; 7] =
        [Button::Up, Button::Down, Button::Left, Button::Right, Button::Center, Button::Back, Button::Any];
    pub fn name(self) -> &'static str {
        match self {
            Button::Up => "up",
            Button::Down => "down",
            Button::Left => "left",
            Button::Right => "right",
            Button::Center => "center",
            Button::Back => "back",
            Button::Any => "any",
        }
    }
    pub fn from_name(s: &str) -> Option<Self> {
        Button::ALL.iter().copied().find(|b| b.name() == s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MotorReading {
    Degrees,
    Rotations,
    /// Current speed in percent (-100..100).
    Speed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SensorRead {
    /// `touch(1).pressed` (bool)
    Touch(u8),
    Color(u8, ColorMode),
    Ultrasonic(u8, UltrasonicMode),
    Gyro(u8, GyroMode),
    /// `infrared(4).proximity` 0..100
    InfraredProximity(u8),
    /// `button.center` (bool)
    Button(Button),
    /// `button.id` – EV3-G Brick Buttons measure: 0 none, 1 left, 2 center, 3 right, 4 up, 5 down.
    ButtonId,
    /// `timer(1)` seconds since reset (1..8)
    Timer(u8),
    /// `motor.B.degrees` etc. (also medium motors; reading does not care about the kind)
    Motor(MotorPort, MotorReading),
}

impl SensorRead {
    pub fn ty(&self) -> Type {
        match self {
            SensorRead::Touch(_) | SensorRead::Button(_) => Type::Bool,
            _ => Type::Number,
        }
    }
}
