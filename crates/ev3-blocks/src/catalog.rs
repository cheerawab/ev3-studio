//! The block catalog: block types (one per IR construct), Blockly JSON definitions, toolbox
//! categories, colours and the zh-Hant/en message table.
//!
//! Labels are written as `%{BKY_<KEY>}` references inside the Blockly definitions; the frontend
//! replaces them with `messages[lang][KEY]` before registering the blocks, so switching the
//! language means re-registering the definitions and reloading the workspace.

use crate::BlockDiag;
use ev3_ir::Lang;
use serde_json::{json, Map, Value};

/// Connection check of a value input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    Number,
    Boolean,
    Any,
}

/// Default (shadow) value of a value input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Dflt {
    Num(f64),
    Text(&'static str),
    None,
}

pub(crate) type Options = &'static [(&'static str, &'static str)];

#[derive(Clone, Copy, Debug)]
pub(crate) enum Arg {
    /// Value input (name, check, default shadow).
    Input(&'static str, Check, Dflt),
    /// Statement input.
    Body(&'static str),
    /// Dropdown: options are (value, label); a label starting with `EV3_` is a message key.
    Drop(&'static str, Options),
    /// Dropdown that keeps any value (`field_ev3_dropdown`): numbers that may be out of range in
    /// a program typed as text (ports, timers, fonts) still load.
    DropAny(&'static str, Options),
    /// Variable reference (`field_ev3_var`): value = variable name; kinds offered in the menu.
    Var(&'static str, &'static [&'static str]),
    /// Text input field (default text).
    Text(&'static str, &'static str),
    /// Number field (default value).
    Num(&'static str, f64),
    /// Label that is not serialised (filled by a mutator).
    Label(&'static str),
    /// A picture of the drawing pad (`field_ev3_picture`): value = "30x20:5,3,2"; a click opens
    /// the pad.
    Picture(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Out {
    Number,
    Boolean,
    Text,
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// main / thread / def: start of a statement stack.
    Hat,
    /// The variables hat: start of a stack of declarations.
    VarsHat,
    Stmt,
    /// Variable declaration (only under the variables hat).
    Decl,
    Expr(Out),
}

pub(crate) struct Spec {
    pub ty: &'static str,
    pub style: &'static str,
    pub shape: Shape,
    /// Message lines: a message key, or a literal starting with `%` (e.g. `"%1"`), plus the
    /// arguments referenced by `%1..%n` in that line.
    pub lines: &'static [(&'static str, &'static [Arg])],
    pub mutator: Option<&'static str>,
}

impl Spec {
    pub fn args(&self) -> impl Iterator<Item = &'static Arg> {
        self.lines.iter().flat_map(|l| l.1.iter())
    }
    /// Check and default of a value input.
    pub fn input(&self, name: &str) -> Option<(Check, Dflt)> {
        self.args().find_map(|a| match a {
            Arg::Input(n, c, d) if *n == name => Some((*c, *d)),
            _ => None,
        })
    }
    pub fn tooltip_key(&self) -> String {
        format!("{}_TIP", self.ty.to_ascii_uppercase())
    }
}

// ------------------------------------------------------------------ options

pub(crate) const MOTOR_PORTS: Options = &[("A", "A"), ("B", "B"), ("C", "C"), ("D", "D")];
pub(crate) const SENSOR_PORTS: Options = &[("1", "1"), ("2", "2"), ("3", "3"), ("4", "4")];
pub(crate) const TIMERS: Options =
    &[("1", "1"), ("2", "2"), ("3", "3"), ("4", "4"), ("5", "5"), ("6", "6"), ("7", "7"), ("8", "8")];
pub(crate) const KINDS: Options = &[("LARGE", "EV3_OPT_LARGE"), ("MEDIUM", "EV3_OPT_MEDIUM")];
pub(crate) const UNITS: Options =
    &[("ROTATIONS", "EV3_OPT_ROTATIONS"), ("DEGREES", "EV3_OPT_DEGREES"), ("SECONDS", "EV3_OPT_SECONDS")];
pub(crate) const ENDS: Options = &[("BRAKE", "EV3_OPT_BRAKE"), ("COAST", "EV3_OPT_COAST")];
pub(crate) const COLORS: Options = &[("BLACK", "EV3_OPT_BLACK"), ("WHITE", "EV3_OPT_WHITE")];
pub(crate) const FILLS: Options = &[("OUTLINE", "EV3_OPT_OUTLINE"), ("FILL", "EV3_OPT_FILLED")];
pub(crate) const FONTS: Options =
    &[("0", "EV3_OPT_FONT_NORMAL"), ("1", "EV3_OPT_FONT_BOLD"), ("2", "EV3_OPT_FONT_LARGE")];
pub(crate) const BOOLS: Options = &[("TRUE", "EV3_OPT_TRUE"), ("FALSE", "EV3_OPT_FALSE")];
pub(crate) const ARITH: Options =
    &[("ADD", "+"), ("SUB", "−"), ("MUL", "×"), ("DIV", "÷"), ("MOD", "%"), ("POW", "^")];
pub(crate) const COMPARE: Options = &[("LT", "<"), ("LE", "≤"), ("GT", ">"), ("GE", "≥"), ("EQ", "="), ("NE", "≠")];
pub(crate) const LOGIC: Options = &[("AND", "EV3_OPT_AND"), ("OR", "EV3_OPT_OR")];
pub(crate) const MATH: Options = &[
    ("abs", "EV3_OPT_ABS"),
    ("sqrt", "EV3_OPT_SQRT"),
    ("round", "EV3_OPT_ROUND"),
    ("floor", "EV3_OPT_FLOOR"),
    ("ceil", "EV3_OPT_CEIL"),
    ("sin", "sin"),
    ("cos", "cos"),
    ("tan", "tan"),
    ("asin", "asin"),
    ("acos", "acos"),
    ("atan", "atan"),
    ("ln", "ln"),
    ("log", "log10"),
];
pub(crate) const MINMAX: Options = &[("min", "EV3_OPT_MIN"), ("max", "EV3_OPT_MAX")];
pub(crate) const COLOR_MODES: Options =
    &[("COLOR", "EV3_OPT_COLOR"), ("REFLECTED", "EV3_OPT_REFLECTED"), ("AMBIENT", "EV3_OPT_AMBIENT")];
pub(crate) const US_MODES: Options = &[("CM", "EV3_OPT_CM"), ("INCHES", "EV3_OPT_INCHES")];
pub(crate) const GYRO_MODES: Options = &[("ANGLE", "EV3_OPT_ANGLE"), ("RATE", "EV3_OPT_RATE")];
pub(crate) const BUTTONS: Options = &[
    ("center", "EV3_OPT_BTN_CENTER"),
    ("up", "EV3_OPT_BTN_UP"),
    ("down", "EV3_OPT_BTN_DOWN"),
    ("left", "EV3_OPT_BTN_LEFT"),
    ("right", "EV3_OPT_BTN_RIGHT"),
    ("back", "EV3_OPT_BTN_BACK"),
    ("any", "EV3_OPT_BTN_ANY"),
];
pub(crate) const MOTOR_READS: Options =
    &[("DEGREES", "EV3_OPT_READ_DEGREES"), ("ROTATIONS", "EV3_OPT_READ_ROTATIONS"), ("SPEED", "EV3_OPT_READ_SPEED")];
pub(crate) const LIGHTS: Options =
    &[("GREEN", "EV3_OPT_GREEN"), ("ORANGE", "EV3_OPT_ORANGE"), ("RED", "EV3_OPT_RED"), ("OFF", "EV3_OPT_OFF")];
pub(crate) const LIGHT_MODES: Options = &[("STEADY", "EV3_OPT_STEADY"), ("PULSE", "EV3_OPT_PULSE")];
pub(crate) const WAITS: Options = &[("WAIT", "EV3_OPT_WAIT"), ("NOWAIT", "EV3_OPT_NOWAIT")];

const SCALARS: &[&str] = &["number", "text", "bool"];
const NUMBERS: &[&str] = &["number"];
const LISTS: &[&str] = &["list"];

use Arg::*;
use Check::{Any as CA, Boolean as CB, Number as CN};

const fn n(v: f64) -> Dflt {
    Dflt::Num(v)
}
const NONE: Dflt = Dflt::None;

const KIND: Arg = Drop("KIND", KINDS);
const MPORT: Arg = Drop("PORT", MOTOR_PORTS);
const LEFT: Arg = Drop("LEFT", MOTOR_PORTS);
const RIGHT: Arg = Drop("RIGHT", MOTOR_PORTS);
const SPORT: Arg = DropAny("PORT", SENSOR_PORTS);
const UNIT: Arg = Drop("UNIT", UNITS);
const END: Arg = Drop("END", ENDS);
const COLOR: Arg = Drop("COLOR", COLORS);
const FILL: Arg = Drop("FILL", FILLS);
const COND: Arg = Input("COND", CB, NONE);
const DO: Arg = Body("DO");

macro_rules! spec {
    ($ty:literal, $style:literal, $shape:expr, [$(($msg:literal, [$($a:expr),*])),*]) => {
        Spec { ty: $ty, style: $style, shape: $shape, lines: &[$(($msg, &[$($a),*])),*], mutator: None }
    };
    ($ty:literal, $style:literal, $shape:expr, [$(($msg:literal, [$($a:expr),*])),*], $mutator:literal) => {
        Spec { ty: $ty, style: $style, shape: $shape, lines: &[$(($msg, &[$($a),*])),*], mutator: Some($mutator) }
    };
}

const STMT: Shape = Shape::Stmt;
const NUM: Shape = Shape::Expr(Out::Number);
const BOOL: Shape = Shape::Expr(Out::Boolean);

/// Every block type. The first word of `style` names the category colour.
pub(crate) static SPECS: &[Spec] = &[
    // ---- hats
    spec!("ev3_main", "ev3_hat", Shape::Hat, [("EV3_MAIN", [])]),
    spec!("ev3_thread", "ev3_hat", Shape::Hat, [("EV3_THREAD", [])]),
    spec!("ev3_def", "ev3_def", Shape::Hat, [("EV3_DEF", [Text("NAME", "my_block"), Text("PARAMS", "")])]),
    spec!("ev3_vars", "ev3_vars", Shape::VarsHat, [("EV3_VARS", [])]),
    // ---- declarations
    spec!("ev3_decl_number", "ev3_variables", Shape::Decl, [("EV3_DECL_NUMBER", [Text("NAME", "x"), Num("VALUE", 0.0)])]),
    spec!("ev3_decl_text", "ev3_variables", Shape::Decl, [("EV3_DECL_TEXT", [Text("NAME", "s"), Text("VALUE", "")])]),
    spec!("ev3_decl_bool", "ev3_variables", Shape::Decl, [("EV3_DECL_BOOL", [Text("NAME", "flag"), Drop("VALUE", BOOLS)])]),
    spec!("ev3_decl_image", "ev3_display", Shape::Decl, [("EV3_DECL_IMAGE", [Text("NAME", "pic"), Picture("VALUE")])]),
    spec!("ev3_decl_list", "ev3_lists", Shape::Decl, [("EV3_DECL_LIST", [Text("NAME", "list"), Text("VALUE", "")])]),
    // ---- control
    spec!("ev3_wait", "ev3_control", STMT, [("EV3_WAIT", [Input("SECONDS", CN, n(1.0))])]),
    spec!("ev3_wait_until", "ev3_control", STMT, [("EV3_WAIT_UNTIL", [COND])]),
    spec!("ev3_repeat", "ev3_control", STMT, [("EV3_REPEAT", [Input("COUNT", CN, n(10.0))]), ("%1", [DO])]),
    spec!("ev3_forever", "ev3_control", STMT, [("EV3_FOREVER", []), ("%1", [DO])]),
    spec!("ev3_while", "ev3_control", STMT, [("EV3_WHILE", [COND]), ("%1", [DO])]),
    spec!("ev3_repeat_until", "ev3_control", STMT, [("EV3_REPEAT_UNTIL", [COND]), ("%1", [DO])]),
    spec!("ev3_if", "ev3_control", STMT, [("EV3_IF", [COND]), ("%1", [DO])]),
    spec!("ev3_if_else", "ev3_control", STMT, [("EV3_IF", [COND]), ("%1", [DO]), ("EV3_ELSE", []), ("%1", [Body("ELSE")])]),
    spec!("ev3_break", "ev3_control", STMT, [("EV3_BREAK", [])]),
    spec!("ev3_stop", "ev3_control", STMT, [("EV3_STOP", [])]),
    spec!("ev3_comment", "ev3_comment", STMT, [("EV3_COMMENT", [Text("TEXT", "")])]),
    spec!("ev3_unsupported", "ev3_unsupported", STMT, [("EV3_UNSUPPORTED", [Label("TARGET")])], "ev3_unsupported_mutator"),
    // ---- motors
    spec!("ev3_motor_on_for", "ev3_motors", STMT, [("EV3_MOTOR_ON_FOR", [KIND, MPORT, Input("POWER", CN, n(50.0)), Input("AMOUNT", CN, n(1.0)), UNIT, END])]),
    spec!("ev3_motor_on", "ev3_motors", STMT, [("EV3_MOTOR_ON", [KIND, MPORT, Input("POWER", CN, n(50.0))])]),
    spec!("ev3_motor_raw", "ev3_motors", STMT, [("EV3_MOTOR_RAW", [KIND, MPORT, Input("POWER", CN, n(50.0))])]),
    spec!("ev3_motor_off", "ev3_motors", STMT, [("EV3_MOTOR_OFF", [KIND, MPORT, END])]),
    spec!("ev3_motor_reset", "ev3_motors", STMT, [("EV3_MOTOR_RESET", [KIND, MPORT])]),
    spec!("ev3_tank_on_for", "ev3_motors", STMT, [("EV3_TANK_ON_FOR", [LEFT, RIGHT, Input("POWER_L", CN, n(50.0)), Input("POWER_R", CN, n(50.0)), Input("AMOUNT", CN, n(1.0)), UNIT, END])]),
    spec!("ev3_tank_on", "ev3_motors", STMT, [("EV3_TANK_ON", [LEFT, RIGHT, Input("POWER_L", CN, n(50.0)), Input("POWER_R", CN, n(50.0))])]),
    spec!("ev3_tank_off", "ev3_motors", STMT, [("EV3_TANK_OFF", [LEFT, RIGHT, END])]),
    spec!("ev3_steer_on_for", "ev3_motors", STMT, [("EV3_STEER_ON_FOR", [LEFT, RIGHT, Input("STEERING", CN, n(0.0)), Input("POWER", CN, n(50.0)), Input("AMOUNT", CN, n(1.0)), UNIT, END])]),
    spec!("ev3_steer_on", "ev3_motors", STMT, [("EV3_STEER_ON", [LEFT, RIGHT, Input("STEERING", CN, n(0.0)), Input("POWER", CN, n(50.0))])]),
    spec!("ev3_steer_off", "ev3_motors", STMT, [("EV3_STEER_OFF", [LEFT, RIGHT, END])]),
    // ---- sensors
    spec!("ev3_touch", "ev3_sensors", BOOL, [("EV3_TOUCH", [SPORT])]),
    spec!("ev3_button", "ev3_sensors", BOOL, [("EV3_BUTTON", [Drop("BUTTON", BUTTONS)])]),
    spec!("ev3_button_id", "ev3_sensors", NUM, [("EV3_BUTTON_ID", [])]),
    spec!("ev3_color", "ev3_sensors", NUM, [("EV3_COLOR", [SPORT, Drop("MODE", COLOR_MODES)])]),
    spec!("ev3_ultrasonic", "ev3_sensors", NUM, [("EV3_ULTRASONIC", [SPORT, Drop("MODE", US_MODES)])]),
    spec!("ev3_gyro", "ev3_sensors", NUM, [("EV3_GYRO", [SPORT, Drop("MODE", GYRO_MODES)])]),
    spec!("ev3_gyro_reset", "ev3_sensors", STMT, [("EV3_GYRO_RESET", [SPORT])]),
    spec!("ev3_infrared", "ev3_sensors", NUM, [("EV3_INFRARED", [SPORT])]),
    spec!("ev3_motor_read", "ev3_sensors", NUM, [("EV3_MOTOR_READ", [MPORT, Drop("MODE", MOTOR_READS)])]),
    spec!("ev3_timer", "ev3_sensors", NUM, [("EV3_TIMER", [DropAny("TIMER", TIMERS)])]),
    spec!("ev3_timer_reset", "ev3_sensors", STMT, [("EV3_TIMER_RESET", [DropAny("TIMER", TIMERS)])]),
    // ---- operators
    spec!("ev3_arith", "ev3_operators", NUM, [("%1 %2 %3", [Input("A", CN, n(0.0)), Drop("OP", ARITH), Input("B", CN, n(0.0))])]),
    spec!("ev3_join", "ev3_operators", Shape::Expr(Out::Text), [("EV3_JOIN", [Input("A", CA, Dflt::Text("Hello, ")), Input("B", CA, Dflt::Text("EV3"))])]),
    spec!("ev3_compare", "ev3_operators", BOOL, [("%1 %2 %3", [Input("A", CA, n(0.0)), Drop("OP", COMPARE), Input("B", CA, n(50.0))])]),
    spec!("ev3_logic", "ev3_operators", BOOL, [("%1 %2 %3", [Input("A", CB, NONE), Drop("OP", LOGIC), Input("B", CB, NONE)])]),
    spec!("ev3_not", "ev3_operators", BOOL, [("EV3_NOT", [Input("X", CB, NONE)])]),
    spec!("ev3_negate", "ev3_operators", NUM, [("EV3_NEGATE", [Input("X", CN, n(1.0))])]),
    spec!("ev3_math", "ev3_operators", NUM, [("EV3_MATH", [Drop("FUNC", MATH), Input("X", CN, n(9.0))])]),
    spec!("ev3_minmax", "ev3_operators", NUM, [("EV3_MINMAX", [Drop("FUNC", MINMAX), Input("A", CN, n(1.0)), Input("B", CN, n(2.0))])]),
    spec!("ev3_random", "ev3_operators", NUM, [("EV3_RANDOM", [Input("LO", CN, n(1.0)), Input("HI", CN, n(10.0))])]),
    spec!("ev3_number", "ev3_operators", NUM, [("%1", [Num("NUM", 0.0)])]),
    spec!("ev3_text", "ev3_operators", Shape::Expr(Out::Text), [("%1", [Text("TEXT", "")])]),
    spec!("ev3_bool", "ev3_operators", BOOL, [("%1", [Drop("BOOL", BOOLS)])]),
    // ---- variables and lists
    spec!("ev3_var", "ev3_variables", Shape::Expr(Out::Any), [("%1", [Var("VAR", SCALARS)])]),
    spec!("ev3_set", "ev3_variables", STMT, [("EV3_SET", [Var("VAR", SCALARS), Input("VALUE", CA, n(0.0))])]),
    spec!("ev3_change", "ev3_variables", STMT, [("EV3_CHANGE", [Var("VAR", NUMBERS), Input("VALUE", CN, n(1.0))])]),
    spec!("ev3_list_item", "ev3_lists", NUM, [("EV3_LIST_ITEM", [Var("VAR", LISTS), Input("INDEX", CN, n(0.0))])]),
    spec!("ev3_list_length", "ev3_lists", NUM, [("EV3_LIST_LENGTH", [Var("VAR", LISTS)])]),
    spec!("ev3_list_set", "ev3_lists", STMT, [("EV3_LIST_SET", [Var("VAR", LISTS), Input("INDEX", CN, n(0.0)), Input("VALUE", CN, n(0.0))])]),
    spec!("ev3_list_append", "ev3_lists", STMT, [("EV3_LIST_APPEND", [Var("VAR", LISTS), Input("VALUE", CN, n(0.0))])]),
    // ---- display
    spec!("ev3_screen_clear", "ev3_display", STMT, [("EV3_SCREEN_CLEAR", [])]),
    spec!("ev3_screen_text", "ev3_display", STMT, [("EV3_SCREEN_TEXT", [Input("X", CN, n(0.0)), Input("Y", CN, n(0.0)), Input("VALUE", CA, Dflt::Text("Hello")), DropAny("FONT", FONTS), COLOR])]),
    spec!("ev3_screen_line", "ev3_display", STMT, [("EV3_SCREEN_LINE", [Input("X1", CN, n(0.0)), Input("Y1", CN, n(0.0)), Input("X2", CN, n(177.0)), Input("Y2", CN, n(127.0)), COLOR])]),
    spec!("ev3_screen_rect", "ev3_display", STMT, [("EV3_SCREEN_RECT", [FILL, Input("X", CN, n(10.0)), Input("Y", CN, n(10.0)), Input("W", CN, n(50.0)), Input("H", CN, n(30.0)), COLOR])]),
    spec!("ev3_screen_circle", "ev3_display", STMT, [("EV3_SCREEN_CIRCLE", [FILL, Input("X", CN, n(88.0)), Input("Y", CN, n(64.0)), Input("R", CN, n(20.0)), COLOR])]),
    spec!("ev3_screen_image", "ev3_display", STMT, [("EV3_SCREEN_IMAGE", [Var("NAME", &["image"]), Input("X", CN, n(0.0)), Input("Y", CN, n(0.0)), COLOR])]),
    spec!("ev3_screen_pixel", "ev3_display", STMT, [("EV3_SCREEN_PIXEL", [Input("X", CN, n(88.0)), Input("Y", CN, n(64.0)), COLOR])]),
    spec!("ev3_screen_update", "ev3_display", STMT, [("EV3_SCREEN_UPDATE", [])]),
    // ---- sound and light
    spec!("ev3_sound_tone", "ev3_sound", STMT, [("EV3_SOUND_TONE", [Input("FREQ", CN, n(440.0)), Input("SECONDS", CN, n(0.5)), Input("VOLUME", CN, n(100.0)), Drop("WAIT", WAITS)])]),
    spec!("ev3_sound_stop", "ev3_sound", STMT, [("EV3_SOUND_STOP", [])]),
    spec!("ev3_light", "ev3_sound", STMT, [("EV3_LIGHT", [Drop("COLOR", LIGHTS), Drop("MODE", LIGHT_MODES)])]),
    // ---- my blocks
    spec!("ev3_call", "ev3_myblocks", STMT, [("EV3_CALL", [Label("NAME")])], "ev3_call_mutator"),
];

pub(crate) fn spec(ty: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.ty == ty)
}

// ------------------------------------------------------------------ styles and categories

/// (style, primary colour, hat?)
pub(crate) static STYLES: &[(&str, &str, bool)] = &[
    ("ev3_motors", "#2F74D0", false),
    ("ev3_sensors", "#1A88B0", false),
    ("ev3_control", "#D47500", false),
    ("ev3_hat", "#C28F00", true),
    ("ev3_operators", "#38963F", false),
    ("ev3_variables", "#DB6016", false),
    ("ev3_vars", "#DB6016", true),
    ("ev3_lists", "#C44A14", false),
    ("ev3_display", "#7C4FD4", false),
    ("ev3_sound", "#AE45AE", false),
    ("ev3_myblocks", "#D6406A", false),
    ("ev3_def", "#D6406A", true),
    ("ev3_comment", "#77828A", false),
    ("ev3_unsupported", "#A86E00", false),
];

fn mix(hex: &str, with: (u8, u8, u8), t: f64) -> String {
    let c = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0) as f64;
    let m = |a: f64, b: u8| (a + (b as f64 - a) * t).round().clamp(0.0, 255.0) as u8;
    format!("#{:02X}{:02X}{:02X}", m(c(1), with.0), m(c(3), with.1), m(c(5), with.2))
}

pub(crate) fn style_colour(style: &str) -> &'static str {
    STYLES.iter().find(|s| s.0 == style).map(|s| s.1).unwrap_or("#777777")
}

/// Toolbox entry of a category.
enum Item {
    /// Block type plus field values that differ from the first dropdown option.
    Block(&'static str, &'static [(&'static str, &'static str)]),
    Sep,
}
use Item::{Block as Blk, Sep};

/// (id, name key, style, custom flyout, items)
type CategorySpec = (&'static str, &'static str, &'static str, Option<&'static str>, &'static [Item]);

static CATEGORIES: &[CategorySpec] = &[
    // One category for each kind of thing that can be plugged in (the owner's wish): the two
    // motors apart, driving with two motors, every sensor on its own, then the brick's own inputs.
    (
        "motor_large",
        "EV3_CAT_MOTOR_LARGE",
        "ev3_motors",
        None,
        &[
            Blk("ev3_motor_on_for", &[("PORT", "B"), ("KIND", "LARGE")]),
            Blk("ev3_motor_on", &[("PORT", "B"), ("KIND", "LARGE")]),
            Blk("ev3_motor_raw", &[("PORT", "B"), ("KIND", "LARGE")]),
            Blk("ev3_motor_off", &[("PORT", "B"), ("KIND", "LARGE")]),
            Blk("ev3_motor_reset", &[("PORT", "B"), ("KIND", "LARGE")]),
            Sep,
            Blk("ev3_motor_read", &[("PORT", "B")]),
        ],
    ),
    (
        "motor_medium",
        "EV3_CAT_MOTOR_MEDIUM",
        "ev3_motors",
        None,
        &[
            Blk("ev3_motor_on_for", &[("PORT", "A"), ("KIND", "MEDIUM")]),
            Blk("ev3_motor_on", &[("PORT", "A"), ("KIND", "MEDIUM")]),
            Blk("ev3_motor_raw", &[("PORT", "A"), ("KIND", "MEDIUM")]),
            Blk("ev3_motor_off", &[("PORT", "A"), ("KIND", "MEDIUM")]),
            Blk("ev3_motor_reset", &[("PORT", "A"), ("KIND", "MEDIUM")]),
            Sep,
            Blk("ev3_motor_read", &[("PORT", "A")]),
        ],
    ),
    (
        "drive",
        "EV3_CAT_DRIVE",
        "ev3_motors",
        None,
        &[
            Blk("ev3_tank_on_for", &[("LEFT", "B"), ("RIGHT", "C")]),
            Blk("ev3_tank_on", &[("LEFT", "B"), ("RIGHT", "C")]),
            Blk("ev3_tank_off", &[("LEFT", "B"), ("RIGHT", "C")]),
            Sep,
            Blk("ev3_steer_on_for", &[("LEFT", "B"), ("RIGHT", "C")]),
            Blk("ev3_steer_on", &[("LEFT", "B"), ("RIGHT", "C")]),
            Blk("ev3_steer_off", &[("LEFT", "B"), ("RIGHT", "C")]),
        ],
    ),
    ("touch", "EV3_CAT_TOUCH", "ev3_sensors", None, &[Blk("ev3_touch", &[])]),
    (
        "color",
        "EV3_CAT_COLOR",
        "ev3_sensors",
        None,
        &[
            Blk("ev3_color", &[("PORT", "3")]),
            Blk("ev3_color", &[("PORT", "3"), ("MODE", "REFLECTED")]),
            Blk("ev3_color", &[("PORT", "3"), ("MODE", "AMBIENT")]),
        ],
    ),
    (
        "ultrasonic",
        "EV3_CAT_ULTRASONIC",
        "ev3_sensors",
        None,
        &[Blk("ev3_ultrasonic", &[("PORT", "4")]), Blk("ev3_ultrasonic", &[("PORT", "4"), ("MODE", "INCHES")])],
    ),
    (
        "gyro",
        "EV3_CAT_GYRO",
        "ev3_sensors",
        None,
        &[Blk("ev3_gyro", &[("PORT", "2")]), Blk("ev3_gyro", &[("PORT", "2"), ("MODE", "RATE")]), Blk("ev3_gyro_reset", &[("PORT", "2")])],
    ),
    ("infrared", "EV3_CAT_INFRARED", "ev3_sensors", None, &[Blk("ev3_infrared", &[("PORT", "4")])]),
    (
        "brick",
        "EV3_CAT_BRICK",
        "ev3_sensors",
        None,
        &[Blk("ev3_button", &[]), Blk("ev3_button_id", &[]), Sep, Blk("ev3_timer", &[]), Blk("ev3_timer_reset", &[])],
    ),
    (
        "control",
        "EV3_CAT_CONTROL",
        "ev3_control",
        None,
        &[
            Blk("ev3_main", &[]),
            Blk("ev3_thread", &[]),
            Sep,
            Blk("ev3_wait", &[]),
            Blk("ev3_wait_until", &[]),
            Sep,
            Blk("ev3_repeat", &[]),
            Blk("ev3_forever", &[]),
            Blk("ev3_while", &[]),
            Blk("ev3_repeat_until", &[]),
            Blk("ev3_break", &[]),
            Sep,
            Blk("ev3_if", &[]),
            Blk("ev3_if_else", &[]),
            Sep,
            Blk("ev3_stop", &[]),
            Blk("ev3_comment", &[]),
        ],
    ),
    (
        "operators",
        "EV3_CAT_OPERATORS",
        "ev3_operators",
        None,
        &[
            Blk("ev3_arith", &[]),
            Blk("ev3_arith", &[("OP", "SUB")]),
            Blk("ev3_arith", &[("OP", "MUL")]),
            Blk("ev3_arith", &[("OP", "DIV")]),
            Blk("ev3_negate", &[]),
            Sep,
            Blk("ev3_random", &[]),
            Sep,
            Blk("ev3_compare", &[("OP", "GT")]),
            Blk("ev3_compare", &[]),
            Blk("ev3_compare", &[("OP", "EQ")]),
            Sep,
            Blk("ev3_logic", &[]),
            Blk("ev3_logic", &[("OP", "OR")]),
            Blk("ev3_not", &[]),
            Blk("ev3_bool", &[]),
            Sep,
            Blk("ev3_join", &[]),
            Blk("ev3_text", &[]),
            Sep,
            Blk("ev3_math", &[]),
            Blk("ev3_minmax", &[]),
        ],
    ),
    ("variables", "EV3_CAT_VARIABLES", "ev3_variables", Some("EV3_VARIABLES"), &[]),
    (
        "display",
        "EV3_CAT_DISPLAY",
        "ev3_display",
        None,
        &[
            Blk("ev3_screen_clear", &[]),
            Blk("ev3_screen_text", &[]),
            Sep,
            Blk("ev3_screen_line", &[]),
            Blk("ev3_screen_rect", &[]),
            Blk("ev3_screen_circle", &[]),
            Blk("ev3_screen_pixel", &[]),
            Blk("ev3_screen_image", &[]),
            Sep,
            Blk("ev3_screen_update", &[]),
        ],
    ),
    (
        "sound",
        "EV3_CAT_SOUND",
        "ev3_sound",
        None,
        &[Blk("ev3_sound_tone", &[]), Blk("ev3_sound_stop", &[]), Sep, Blk("ev3_light", &[]), Blk("ev3_light", &[("COLOR", "OFF")])],
    ),
    ("myblocks", "EV3_CAT_MYBLOCKS", "ev3_myblocks", Some("EV3_MYBLOCKS"), &[]),
];

/// Port fields the frontend fills from the port configuration (`setPorts`).
/// role: `motor` (with optional kind field), `left`/`right` (two motors), `sensor` (device).
fn port_roles(s: &Spec) -> Vec<Value> {
    let mut v = vec![];
    let sensor = match s.ty {
        "ev3_touch" => Some("touch"),
        "ev3_color" => Some("color"),
        "ev3_ultrasonic" => Some("ultrasonic"),
        "ev3_gyro" | "ev3_gyro_reset" => Some("gyro"),
        "ev3_infrared" => Some("infrared"),
        _ => None,
    };
    for a in s.args() {
        match a {
            Drop("PORT", opts) if std::ptr::eq(*opts, MOTOR_PORTS) => {
                let has_kind = s.args().any(|a| matches!(a, Drop("KIND", _)));
                v.push(json!({"field": "PORT", "role": "motor", "kindField": if has_kind { json!("KIND") } else { Value::Null }}));
            }
            Drop("LEFT", _) => v.push(json!({"field": "LEFT", "role": "left"})),
            Drop("RIGHT", _) => v.push(json!({"field": "RIGHT", "role": "right"})),
            DropAny("PORT", _) => {
                if let Some(d) = sensor {
                    v.push(json!({"field": "PORT", "role": "sensor", "device": d}))
                }
            }
            _ => {}
        }
    }
    v
}

// ------------------------------------------------------------------ JSON generation

fn msg_ref(label: &str) -> String {
    if label.starts_with("EV3_") {
        format!("%{{BKY_{label}}}")
    } else {
        label.to_string()
    }
}

fn arg_json(a: &Arg) -> Value {
    let opts = |o: Options| Value::Array(o.iter().map(|(v, l)| json!([msg_ref(l), v])).collect());
    match a {
        Input(name, check, _) => {
            let mut m = json!({"type": "input_value", "name": name});
            match check {
                Check::Number => m["check"] = json!("Number"),
                Check::Boolean => m["check"] = json!("Boolean"),
                Check::Any => {}
            }
            m
        }
        Body(name) => json!({"type": "input_statement", "name": name, "check": "Stmt"}),
        Drop(name, o) => json!({"type": "field_dropdown", "name": name, "options": opts(o)}),
        DropAny(name, o) => json!({"type": "field_ev3_dropdown", "name": name, "options": opts(o)}),
        Var(name, kinds) => json!({"type": "field_ev3_var", "name": name, "kinds": kinds}),
        Text(name, t) => json!({"type": "field_input", "name": name, "text": t}),
        Num(name, v) => json!({"type": "field_number", "name": name, "value": v}),
        Label(name) => json!({"type": "field_label", "name": name, "text": ""}),
        Picture(name) => json!({"type": "field_ev3_picture", "name": name, "text": "1x1:0"}),
    }
}

/// Blockly JSON definition of a block type.
pub(crate) fn definition(s: &Spec) -> Value {
    let mut d = Map::new();
    d.insert("type".into(), json!(s.ty));
    for (i, (msg, args)) in s.lines.iter().enumerate() {
        let text = if msg.starts_with('%') { msg.to_string() } else { format!("%{{BKY_{msg}}}") };
        d.insert(format!("message{i}"), json!(text));
        if !args.is_empty() {
            d.insert(format!("args{i}"), Value::Array(args.iter().map(arg_json).collect()));
        }
    }
    match s.shape {
        Shape::Hat => {
            d.insert("nextStatement".into(), json!("Stmt"));
        }
        Shape::VarsHat => {
            d.insert("nextStatement".into(), json!("VarDecl"));
        }
        Shape::Stmt => {
            d.insert("previousStatement".into(), json!("Stmt"));
            d.insert("nextStatement".into(), json!("Stmt"));
        }
        Shape::Decl => {
            d.insert("previousStatement".into(), json!("VarDecl"));
            d.insert("nextStatement".into(), json!("VarDecl"));
        }
        Shape::Expr(o) => {
            let out = match o {
                Out::Number => json!("Number"),
                Out::Boolean => json!("Boolean"),
                Out::Text => json!("String"),
                Out::Any => Value::Null,
            };
            d.insert("output".into(), out);
        }
    }
    d.insert("inputsInline".into(), json!(true));
    d.insert("style".into(), json!(s.style));
    d.insert("tooltip".into(), json!(format!("%{{BKY_{}}}", s.tooltip_key())));
    if let Some(m) = s.mutator {
        d.insert("mutator".into(), json!(m));
    }
    Value::Object(d)
}

/// Default shadow block (no id) of a value input.
pub(crate) fn default_shadow(d: Dflt) -> Option<Value> {
    match d {
        Dflt::Num(v) => Some(json!({"type": "ev3_number", "fields": {"NUM": crate::to_blocks::num_json(v)}})),
        Dflt::Text(t) => Some(json!({"type": "ev3_text", "fields": {"TEXT": t}})),
        Dflt::None => None,
    }
}

/// Toolbox/flyout item of a block type with default shadows and the given field values.
pub(crate) fn toolbox_block(s: &Spec, fields: &[(&str, &str)]) -> Value {
    let mut item = json!({"kind": "block", "type": s.ty});
    let mut inputs = Map::new();
    for a in s.args() {
        if let Input(name, _, d) = a {
            if let Some(sh) = default_shadow(*d) {
                inputs.insert(name.to_string(), json!({ "shadow": sh }));
            }
        }
    }
    if !inputs.is_empty() {
        item["inputs"] = Value::Object(inputs);
    }
    if !fields.is_empty() {
        let f: Map<String, Value> = fields.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        item["fields"] = Value::Object(f);
    }
    item
}

/// The complete catalog (see `docs/STAGE_B_CONTRACTS.md`).
pub fn catalog() -> Value {
    let styles: Map<String, Value> = STYLES
        .iter()
        .map(|(name, c, hat)| {
            let mut st = json!({
                "colourPrimary": c,
                "colourSecondary": mix(c, (255, 255, 255), 0.3),
                "colourTertiary": mix(c, (0, 0, 0), 0.25),
            });
            if *hat {
                st["hat"] = json!("cap");
            }
            (name.to_string(), st)
        })
        .collect();
    let categories: Vec<Value> = CATEGORIES
        .iter()
        .map(|(id, key, style, custom, items)| {
            let contents: Vec<Value> = items
                .iter()
                .map(|it| match it {
                    Blk(ty, fields) => toolbox_block(spec(ty).expect("toolbox block has a spec"), fields),
                    Sep => json!({"kind": "sep", "gap": "28"}),
                })
                .collect();
            json!({
                "id": id,
                "nameKey": key,
                "name": {"zh-Hant": tr(Lang::ZhHant, key), "en": tr(Lang::En, key)},
                "style": style,
                "colour": style_colour(style),
                "custom": custom,
                "contents": contents,
            })
        })
        .collect();
    let templates: Map<String, Value> = SPECS.iter().map(|s| (s.ty.to_string(), toolbox_block(s, &[]))).collect();
    let ports: Map<String, Value> = SPECS
        .iter()
        .filter_map(|s| {
            let r = port_roles(s);
            (!r.is_empty()).then(|| (s.ty.to_string(), Value::Array(r)))
        })
        .collect();
    let mut zh = Map::new();
    let mut en = Map::new();
    for (k, z, e) in MESSAGES {
        zh.insert(k.to_string(), json!(z));
        en.insert(k.to_string(), json!(e));
    }
    json!({
        "version": 1,
        "styles": styles,
        "categories": categories,
        "blocks": SPECS.iter().map(definition).collect::<Vec<_>>(),
        "templates": templates,
        "ports": ports,
        "messages": {"zh-Hant": zh, "en": en},
    })
}

// ------------------------------------------------------------------ messages

pub fn tr(lang: Lang, key: &str) -> &'static str {
    MESSAGES
        .iter()
        .find(|m| m.0 == key)
        .map(|m| match lang {
            Lang::ZhHant => m.1,
            Lang::En => m.2,
        })
        .unwrap_or("")
}

/// Rendered message of a block diagnostic.
pub fn block_diag_message(d: &BlockDiag, lang: Lang) -> String {
    let mut s = match MESSAGES.iter().find(|m| m.0 == d.key) {
        Some(m) => match lang {
            Lang::ZhHant => m.1.to_string(),
            Lang::En => m.2.to_string(),
        },
        None => d.key.clone(),
    };
    for (k, v) in &d.args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// (key, zh-Hant, en). Block labels use Blockly's `%1..%n` placeholders.
pub(crate) static MESSAGES: &[(&str, &str, &str)] = &[
    // categories
    ("EV3_CAT_MOTOR_LARGE", "大型馬達", "Large motor"),
    ("EV3_CAT_MOTOR_MEDIUM", "中型馬達", "Medium motor"),
    ("EV3_CAT_DRIVE", "雙馬達", "Drive"),
    ("EV3_CAT_TOUCH", "觸碰", "Touch"),
    ("EV3_CAT_COLOR", "顏色", "Colour"),
    ("EV3_CAT_ULTRASONIC", "超音波", "Ultrasonic"),
    ("EV3_CAT_GYRO", "陀螺儀", "Gyro"),
    ("EV3_CAT_INFRARED", "紅外線", "Infrared"),
    ("EV3_CAT_BRICK", "主機", "Brick"),
    ("EV3_CAT_CONTROL", "控制", "Control"),
    ("EV3_CAT_OPERATORS", "運算", "Operators"),
    ("EV3_CAT_VARIABLES", "變數", "Variables"),
    ("EV3_CAT_DISPLAY", "螢幕", "Display"),
    ("EV3_CAT_SOUND", "聲音", "Sound"),
    ("EV3_CAT_MYBLOCKS", "我的積木", "My Blocks"),
    // hats
    ("EV3_MAIN", "當程式開始", "when program starts"),
    ("EV3_MAIN_TIP", "程式從這裡開始執行。把積木接在下面。", "The program starts here. Snap blocks below it."),
    ("EV3_THREAD", "同時執行", "also run at the same time"),
    ("EV3_THREAD_TIP", "程式開始時，這一串積木會和主程式同時執行。", "When the program starts, this stack runs at the same time as the main program."),
    ("EV3_DEF", "定義積木 %1 參數 %2", "define block %1 parameters %2"),
    ("EV3_DEF_TIP", "做一個自己的積木。參數用逗號分開，例如 a, b: text, c: bool（沒寫型別就是數字）。", "Make your own block. Separate parameters with commas, e.g. a, b: text, c: bool (numbers unless a type is given)."),
    ("EV3_VARS", "變數", "variables"),
    ("EV3_VARS_TIP", "程式用到的變數放在這裡，程式開始前會先設定好起始值。", "The program's variables. They get their starting values before the program starts."),
    // declarations
    ("EV3_DECL_NUMBER", "數字變數 %1 起始值 %2", "number variable %1 starts at %2"),
    ("EV3_DECL_NUMBER_TIP", "一個存數字的變數。", "A variable that holds a number."),
    ("EV3_DECL_TEXT", "文字變數 %1 起始值 %2", "text variable %1 starts as %2"),
    ("EV3_DECL_TEXT_TIP", "一個存文字的變數。", "A variable that holds text."),
    ("EV3_DECL_BOOL", "真假值變數 %1 起始值 %2", "true/false variable %1 starts as %2"),
    ("EV3_DECL_BOOL_TIP", "一個存「真」或「假」的變數。", "A variable that holds true or false."),
    ("EV3_DECL_LIST", "數字清單 %1 起始值 %2", "number list %1 starts as %2"),
    ("EV3_DECL_LIST_TIP", "一串數字。起始值用逗號分開，例如 1, 2, 3；空白表示空清單。", "A list of numbers. Starting values separated by commas, e.g. 1, 2, 3; empty means an empty list."),
    // control
    ("EV3_WAIT", "等待 %1 秒", "wait %1 seconds"),
    ("EV3_WAIT_TIP", "停在這裡等一段時間（秒）。", "Pause for a number of seconds."),
    ("EV3_WAIT_UNTIL", "等待直到 %1", "wait until %1"),
    ("EV3_WAIT_UNTIL_TIP", "停在這裡，直到條件成立。", "Pause until the condition is true."),
    ("EV3_REPEAT", "重複 %1 次", "repeat %1 times"),
    ("EV3_REPEAT_TIP", "把裡面的積木重複執行指定的次數。", "Run the blocks inside a number of times."),
    ("EV3_FOREVER", "重複無限次", "forever"),
    ("EV3_FOREVER_TIP", "一直重複執行裡面的積木（可以用「跳出迴圈」離開）。", "Run the blocks inside again and again (leave with \"break out of loop\")."),
    ("EV3_WHILE", "當 %1 時重複", "repeat while %1"),
    ("EV3_WHILE_TIP", "每一輪開始前檢查條件；條件成立就執行裡面的積木。", "Checks the condition before every round and runs the blocks inside while it is true."),
    ("EV3_REPEAT_UNTIL", "重複直到 %1", "repeat until %1"),
    ("EV3_REPEAT_UNTIL_TIP", "每一輪開始前檢查條件；條件成立就停止重複。", "Checks the condition before every round and stops when it is true."),
    ("EV3_IF", "如果 %1 那麼", "if %1 then"),
    ("EV3_IF_TIP", "條件成立時才執行裡面的積木。", "Runs the blocks inside only when the condition is true."),
    ("EV3_IF_ELSE_TIP", "條件成立時執行上面的積木，否則執行下面的積木。", "Runs the upper blocks when the condition is true, otherwise the lower blocks."),
    ("EV3_ELSE", "否則", "else"),
    ("EV3_BREAK", "跳出迴圈", "break out of loop"),
    ("EV3_BREAK_TIP", "馬上離開最裡面的重複迴圈。", "Leave the innermost loop right away."),
    ("EV3_STOP", "停止程式", "stop program"),
    ("EV3_STOP_TIP", "結束整個程式。", "End the whole program."),
    ("EV3_COMMENT", "註解 %1", "note %1"),
    ("EV3_COMMENT_TIP", "寫給人看的說明，不會執行。", "A note for people to read; it does nothing."),
    ("EV3_UNSUPPORTED", "EV3-G 積木（無法執行）%1", "EV3-G block (cannot run) %1"),
    ("EV3_UNSUPPORTED_TIP", "從 EV3-G 匯入的積木，EV3 Studio 無法執行它，只會在匯出 .ev3 時原封不動保留。", "A block imported from EV3-G. EV3 Studio cannot run it; it is kept unchanged when exporting to .ev3."),
    // motors
    ("EV3_MOTOR_ON_FOR", "%1 馬達 %2 以 %3 % 功率轉 %4 %5 然後 %6", "%1 motor %2 run at %3 % power for %4 %5 then %6"),
    ("EV3_MOTOR_ON_FOR_TIP", "讓馬達轉一段距離或時間，轉完才繼續下一個積木。功率 -100 到 100，負數會反轉。", "Run the motor for a distance or time and wait until it is done. Power -100 to 100; negative runs backwards."),
    ("EV3_MOTOR_ON", "%1 馬達 %2 以 %3 % 功率開始轉", "%1 motor %2 start at %3 % power"),
    ("EV3_MOTOR_ON_TIP", "讓馬達開始轉（會自動維持速度），程式馬上繼續。功率 -100 到 100。", "Start the motor (speed regulated) and continue right away. Power -100 to 100."),
    ("EV3_MOTOR_RAW", "%1 馬達 %2 以 %3 % 功率開始轉（不調速）", "%1 motor %2 start at %3 % power (unregulated)"),
    ("EV3_MOTOR_RAW_TIP", "直接給馬達固定的電力，不自動維持速度（EV3-G 的「無調節馬達」）。", "Give the motor a fixed power without speed regulation (EV3-G \"Unregulated Motor\")."),
    ("EV3_MOTOR_OFF", "%1 馬達 %2 停止並 %3", "%1 motor %2 stop and %3"),
    ("EV3_MOTOR_OFF_TIP", "停止馬達：煞車會馬上停住，滑行會慢慢停下。", "Stop the motor: brake stops at once, coast rolls to a stop."),
    ("EV3_MOTOR_RESET", "%1 馬達 %2 角度歸零", "%1 motor %2 reset rotation"),
    ("EV3_MOTOR_RESET_TIP", "把馬達的旋轉角度感測器設回 0。", "Set the motor's rotation sensor back to 0."),
    ("EV3_TANK_ON_FOR", "坦克移動 %1 %2 左 %3 % 右 %4 % 轉 %5 %6 然後 %7", "tank drive %1 %2 left %3 % right %4 % for %5 %6 then %7"),
    ("EV3_TANK_ON_FOR_TIP", "兩顆大型馬達（先左後右）各用自己的功率轉一段距離或時間，轉完才繼續。", "Two large motors (left, right), each with its own power, for a distance or time; waits until done."),
    ("EV3_TANK_ON", "坦克移動 %1 %2 左 %3 % 右 %4 % 開始", "tank drive %1 %2 left %3 % right %4 % start"),
    ("EV3_TANK_ON_TIP", "兩顆大型馬達（先左後右）各用自己的功率開始轉，程式馬上繼續。", "Start two large motors (left, right), each with its own power; continues right away."),
    ("EV3_TANK_OFF", "坦克移動 %1 %2 停止並 %3", "tank drive %1 %2 stop and %3"),
    ("EV3_TANK_OFF_TIP", "停止兩顆馬達。", "Stop both motors."),
    ("EV3_STEER_ON_FOR", "轉向移動 %1 %2 方向 %3 功率 %4 % 轉 %5 %6 然後 %7", "steering drive %1 %2 steer %3 power %4 % for %5 %6 then %7"),
    ("EV3_STEER_ON_FOR_TIP", "兩顆大型馬達一起移動一段距離或時間。方向 -100（向左）到 100（向右），0 是直走。", "Move with two large motors for a distance or time. Steer -100 (left) to 100 (right), 0 is straight."),
    ("EV3_STEER_ON", "轉向移動 %1 %2 方向 %3 功率 %4 % 開始", "steering drive %1 %2 steer %3 power %4 % start"),
    ("EV3_STEER_ON_TIP", "兩顆大型馬達開始一起移動，程式馬上繼續。方向 -100 到 100。", "Start moving with two large motors and continue right away. Steer -100 to 100."),
    ("EV3_STEER_OFF", "轉向移動 %1 %2 停止並 %3", "steering drive %1 %2 stop and %3"),
    ("EV3_STEER_OFF_TIP", "停止兩顆馬達。", "Stop both motors."),
    // sensors
    ("EV3_TOUCH", "觸碰感測器 %1 被按下", "touch sensor %1 pressed"),
    ("EV3_TOUCH_TIP", "觸碰感測器被按住時是「真」。", "True while the touch sensor is pressed."),
    ("EV3_BUTTON", "主機按鈕 %1 被按下", "brick button %1 pressed"),
    ("EV3_BUTTON_TIP", "主機上的按鈕被按住時是「真」。注意：在主機上按「返回」通常會結束程式。", "True while the brick button is pressed. Note: BACK normally ends the program on the brick."),
    ("EV3_BUTTON_ID", "按下的主機按鈕編號", "pressed brick button number"),
    ("EV3_BUTTON_ID_TIP", "0 沒按、1 左、2 中間、3 右、4 上、5 下。", "0 none, 1 left, 2 center, 3 right, 4 up, 5 down."),
    ("EV3_COLOR", "顏色感測器 %1 的 %2", "color sensor %1 %2"),
    ("EV3_COLOR_TIP", "顏色：0 無、1 黑、2 藍、3 綠、4 黃、5 紅、6 白、7 棕。光的強度：0 到 100。", "Color: 0 none, 1 black, 2 blue, 3 green, 4 yellow, 5 red, 6 white, 7 brown. Light: 0 to 100."),
    ("EV3_ULTRASONIC", "超音波感測器 %1 的距離（%2）", "ultrasonic sensor %1 distance (%2)"),
    ("EV3_ULTRASONIC_TIP", "前方物體的距離。", "Distance to the object in front."),
    ("EV3_GYRO", "陀螺儀感測器 %1 的 %2", "gyro sensor %1 %2"),
    ("EV3_GYRO_TIP", "角度（度）或轉動的快慢（度/秒）。", "Angle (degrees) or rate of turning (degrees per second)."),
    ("EV3_GYRO_RESET", "陀螺儀感測器 %1 角度歸零", "gyro sensor %1 reset angle"),
    ("EV3_GYRO_RESET_TIP", "把陀螺儀的角度設回 0。", "Set the gyro angle back to 0."),
    ("EV3_INFRARED", "紅外線感測器 %1 的距離", "infrared sensor %1 proximity"),
    ("EV3_INFRARED_TIP", "前方物體的遠近，0（很近）到 100（很遠）。", "How close the object in front is, 0 (near) to 100 (far)."),
    ("EV3_MOTOR_READ", "馬達 %1 的 %2", "motor %1 %2"),
    ("EV3_MOTOR_READ_TIP", "馬達轉了幾度、幾圈，或目前的速度（-100 到 100）。", "How many degrees or rotations the motor has turned, or its current speed (-100 to 100)."),
    ("EV3_TIMER", "計時器 %1 的秒數", "timer %1 seconds"),
    ("EV3_TIMER_TIP", "計時器從程式開始（或上次歸零）經過的秒數。", "Seconds since the program started (or the timer was reset)."),
    ("EV3_TIMER_RESET", "計時器 %1 歸零", "reset timer %1"),
    ("EV3_TIMER_RESET_TIP", "讓計時器從 0 開始重新計時。", "Restart the timer from 0."),
    // operators
    ("EV3_ARITH_TIP", "加、減、乘、除、餘數（除完剩下的數）、次方（^）。", "Add, subtract, multiply, divide, remainder (mod), power (^)."),
    ("EV3_JOIN", "%1 接上 %2", "join %1 %2"),
    ("EV3_JOIN_TIP", "把兩段文字（或數字）接在一起。", "Join two pieces of text (or numbers)."),
    ("EV3_COMPARE_TIP", "比較兩個值，結果是「真」或「假」。文字只能用 = 和 ≠ 比較。", "Compare two values; the result is true or false. Text can only be compared with = and ≠."),
    ("EV3_LOGIC_TIP", "「且」：兩個都成立；「或」：至少一個成立。", "\"and\": both are true; \"or\": at least one is true."),
    ("EV3_NOT", "%1 不成立", "not %1"),
    ("EV3_NOT_TIP", "條件不成立時是「真」。", "True when the condition is false."),
    ("EV3_NEGATE", "負 %1", "negative %1"),
    ("EV3_NEGATE_TIP", "把數字變成負的（0 減去它）。", "The negative of a number (0 minus it)."),
    ("EV3_MATH", "%1 %2", "%1 of %2"),
    ("EV3_MATH_TIP", "數學函數。sin、cos、tan 的角度單位是「度」；log10 是以 10 為底，ln 是自然對數。", "Math functions. Angles for sin, cos, tan are in degrees; log10 is base 10, ln is natural."),
    ("EV3_MINMAX", "%2 和 %3 的%1", "%1 of %2 and %3"),
    ("EV3_MINMAX_TIP", "兩個數字中比較小（或比較大）的那個。", "The smaller (or larger) of two numbers."),
    ("EV3_RANDOM", "從 %1 到 %2 隨機選一個整數", "pick random %1 to %2"),
    ("EV3_RANDOM_TIP", "隨機的整數，包含兩端的數字。", "A random whole number, both ends included."),
    ("EV3_NUMBER_TIP", "一個數字。", "A number."),
    ("EV3_TEXT_TIP", "一段文字。", "A piece of text."),
    ("EV3_BOOL_TIP", "「真」或「假」。", "True or false."),
    // variables
    ("EV3_VAR_TIP", "變數（或參數）目前的值。", "The current value of a variable (or parameter)."),
    ("EV3_SET", "把 %1 設為 %2", "set %1 to %2"),
    ("EV3_SET_TIP", "把一個值放進變數。", "Put a value into a variable."),
    ("EV3_CHANGE", "把 %1 增加 %2", "change %1 by %2"),
    ("EV3_CHANGE_TIP", "把數字變數加上一個數（用負數就是減少）。", "Add a number to a number variable (negative to decrease)."),
    ("EV3_LIST_ITEM", "清單 %1 的第 %2 項", "item %2 of list %1"),
    ("EV3_LIST_ITEM_TIP", "清單中的一個數字。位置從 0 開始：第 0 項是第一個。", "One number of the list. Positions start at 0: item 0 is the first."),
    ("EV3_LIST_LENGTH", "清單 %1 的長度", "length of list %1"),
    ("EV3_LIST_LENGTH_TIP", "清單裡有幾個數字。", "How many numbers the list has."),
    ("EV3_LIST_SET", "把清單 %1 的第 %2 項設為 %3", "set item %2 of list %1 to %3"),
    ("EV3_LIST_SET_TIP", "改變清單中的一個數字。位置從 0 開始。", "Change one number of the list. Positions start at 0."),
    ("EV3_LIST_APPEND", "把 %2 加到清單 %1 的最後", "add %2 to the end of list %1"),
    ("EV3_LIST_APPEND_TIP", "在清單最後面加上一個數字。", "Add a number at the end of the list."),
    // display
    ("EV3_SCREEN_CLEAR", "清除螢幕", "clear screen"),
    ("EV3_SCREEN_CLEAR_TIP", "把整個螢幕擦成白色。", "Erase the whole screen to white."),
    ("EV3_SCREEN_TEXT", "在螢幕 x %1 y %2 顯示 %3 %4 %5", "show %3 at x %1 y %2 %4 %5"),
    ("EV3_SCREEN_TEXT_TIP", "在螢幕上寫文字或數字。螢幕 178 × 128 點，(0, 0) 在左上角。白色會把字擦掉。", "Write text or a number on the screen. The screen is 178 × 128 pixels, (0, 0) is the top left. White erases."),
    ("EV3_SCREEN_LINE", "畫線 從 x %1 y %2 到 x %3 y %4 %5", "draw line from x %1 y %2 to x %3 y %4 %5"),
    ("EV3_SCREEN_LINE_TIP", "畫一條直線；白色會把線擦掉。", "Draw a straight line; white erases."),
    ("EV3_SCREEN_RECT", "畫 %1 矩形 x %2 y %3 寬 %4 高 %5 %6", "draw %1 rectangle x %2 y %3 width %4 height %5 %6"),
    ("EV3_SCREEN_RECT_TIP", "畫一個矩形，(x, y) 是左上角。", "Draw a rectangle; (x, y) is its top left corner."),
    ("EV3_SCREEN_CIRCLE", "畫 %1 圓 圓心 x %2 y %3 半徑 %4 %5", "draw %1 circle centre x %2 y %3 radius %4 %5"),
    ("EV3_SCREEN_CIRCLE_TIP", "畫一個圓。", "Draw a circle."),
    ("EV3_SCREEN_IMAGE", "畫圖片 %1 左上角 x %2 y %3 %4", "draw picture %1 top left x %2 y %3 %4"),
    ("EV3_SCREEN_IMAGE_TIP", "把畫板畫好的圖片畫在螢幕上（黑色的部分）。用工具列的「畫板」做新的圖片。", "Draw a picture made in the drawing pad on the screen (its black pixels). Use the \"Drawing pad\" button to make one."),
    ("EV3_DECL_IMAGE", "圖片 %1 %2", "picture %1 %2"),
    ("EV3_DECL_IMAGE_TIP", "畫板畫的圖片。點圖案開啟畫板修改。", "A picture from the drawing pad. Click it to change it in the pad."),
    ("EV3_SCREEN_PIXEL", "畫點 x %1 y %2 %3", "draw pixel x %1 y %2 %3"),
    ("EV3_SCREEN_PIXEL_TIP", "畫一個點。", "Draw one pixel."),
    ("EV3_SCREEN_UPDATE", "立刻更新螢幕畫面", "update screen now"),
    ("EV3_SCREEN_UPDATE_TIP", "平常會自動更新（每一輪迴圈結束和等待之前）；需要時可以立刻更新。", "The screen normally updates by itself (at the end of every loop round and before waits); use this to update right now."),
    // sound and light
    ("EV3_SOUND_TONE", "播放 %1 Hz 的聲音 %2 秒 音量 %3 %4", "play %1 Hz tone for %2 seconds volume %3 %4"),
    ("EV3_SOUND_TONE_TIP", "播放一個音。440 Hz 是 La；音量 0 到 100。", "Play a tone. 440 Hz is A; volume 0 to 100."),
    ("EV3_SOUND_STOP", "停止聲音", "stop sound"),
    ("EV3_SOUND_STOP_TIP", "停止正在播放的聲音。", "Stop the sound that is playing."),
    ("EV3_LIGHT", "狀態燈 %1 %2", "status light %1 %2"),
    ("EV3_LIGHT_TIP", "主機按鈕周圍的燈。", "The light around the brick buttons."),
    // my blocks
    ("EV3_CALL", "執行 %1", "run %1"),
    ("EV3_CALL_TIP", "執行自己定義的積木。", "Run one of your own blocks."),
    // dropdown options
    ("EV3_OPT_LARGE", "大型", "large"),
    ("EV3_OPT_MEDIUM", "中型", "medium"),
    ("EV3_OPT_ROTATIONS", "圈", "rotations"),
    ("EV3_OPT_DEGREES", "度", "degrees"),
    ("EV3_OPT_SECONDS", "秒", "seconds"),
    ("EV3_OPT_BRAKE", "煞車", "brake"),
    ("EV3_OPT_COAST", "滑行", "coast"),
    ("EV3_OPT_BLACK", "黑色", "black"),
    ("EV3_OPT_WHITE", "白色（擦掉）", "white (erase)"),
    ("EV3_OPT_OUTLINE", "空心", "outlined"),
    ("EV3_OPT_FILLED", "實心", "filled"),
    ("EV3_OPT_FONT_NORMAL", "一般字", "normal"),
    ("EV3_OPT_FONT_BOLD", "粗體字", "bold"),
    ("EV3_OPT_FONT_LARGE", "大字", "large"),
    ("EV3_OPT_TRUE", "真", "true"),
    ("EV3_OPT_FALSE", "假", "false"),
    ("EV3_OPT_AND", "且", "and"),
    ("EV3_OPT_OR", "或", "or"),
    ("EV3_OPT_ABS", "絕對值", "abs"),
    ("EV3_OPT_SQRT", "平方根", "sqrt"),
    ("EV3_OPT_ROUND", "四捨五入", "round"),
    ("EV3_OPT_FLOOR", "無條件捨去", "floor"),
    ("EV3_OPT_CEIL", "無條件進位", "ceiling"),
    ("EV3_OPT_MIN", "較小值", "min"),
    ("EV3_OPT_MAX", "較大值", "max"),
    ("EV3_OPT_COLOR", "顏色", "color"),
    ("EV3_OPT_REFLECTED", "反射光強度", "reflected light"),
    ("EV3_OPT_AMBIENT", "環境光強度", "ambient light"),
    ("EV3_OPT_CM", "公分", "cm"),
    ("EV3_OPT_INCHES", "英吋", "inches"),
    ("EV3_OPT_ANGLE", "角度", "angle"),
    ("EV3_OPT_RATE", "轉速（度/秒）", "rate"),
    ("EV3_OPT_BTN_CENTER", "中間", "center"),
    ("EV3_OPT_BTN_UP", "上", "up"),
    ("EV3_OPT_BTN_DOWN", "下", "down"),
    ("EV3_OPT_BTN_LEFT", "左", "left"),
    ("EV3_OPT_BTN_RIGHT", "右", "right"),
    ("EV3_OPT_BTN_BACK", "返回", "back"),
    ("EV3_OPT_BTN_ANY", "任何一個", "any"),
    ("EV3_OPT_READ_DEGREES", "轉動角度", "degrees"),
    ("EV3_OPT_READ_ROTATIONS", "轉動圈數", "rotations"),
    ("EV3_OPT_READ_SPEED", "目前速度", "speed"),
    ("EV3_OPT_GREEN", "綠色", "green"),
    ("EV3_OPT_ORANGE", "橘色", "orange"),
    ("EV3_OPT_RED", "紅色", "red"),
    ("EV3_OPT_OFF", "關掉", "off"),
    ("EV3_OPT_STEADY", "恆亮", "steady"),
    ("EV3_OPT_PULSE", "閃爍", "blinking"),
    ("EV3_OPT_WAIT", "等它播完", "and wait"),
    ("EV3_OPT_NOWAIT", "不等待", "without waiting"),
    // block diagnostics (keys used in BlockDiag)
    ("blocks.empty_input", "這個積木有空的格子，請放入一個值（暫時當作 {value}）", "This block has an empty slot; put a value in it (using {value} for now)"),
    ("blocks.loose", "這些積木沒有接在開頭積木（例如「當程式開始」）下面，不會執行", "These blocks are not attached to a start block (like \"when program starts\") and will not run"),
    ("blocks.misplaced", "這個積木不能放在這裡", "This block cannot be placed here"),
    ("blocks.bad_name", "「{name}」不能當名稱：請用中英文字、數字或底線（_），不要用數字開頭，也不能用保留字", "'{name}' cannot be used as a name: use letters, digits or _, do not start with a digit and do not use a reserved word"),
    ("blocks.empty_name", "請選擇或輸入一個名稱", "Choose or type a name"),
    ("blocks.bad_number", "「{text}」不是數字", "'{text}' is not a number"),
    ("blocks.bad_image", "圖片的資料看不懂（「{text}」），請用畫板重畫", "Could not read the picture data ('{text}'); draw it again in the drawing pad"),
    ("blocks.bad_list", "清單的起始值要寫成用逗號分開的數字，例如 1, 2, 3（看不懂「{text}」）", "A list's starting value is numbers separated by commas, e.g. 1, 2, 3 (could not read '{text}')"),
    ("blocks.bad_params", "參數的寫法不正確：「{text}」（例如 a, b: text, c: bool）", "Invalid parameters: '{text}' (e.g. a, b: text, c: bool)"),
    ("blocks.bad_field", "積木的選項「{value}」不正確", "Invalid option '{value}'"),
    ("blocks.comment_ignored", "這個積木上的註解不會被保存（請改用「註解」積木）", "The comment on this block is not saved (use a note block instead)"),
    ("blocks.unknown_block", "不認識的積木「{type}」", "Unknown block '{type}'"),
];
