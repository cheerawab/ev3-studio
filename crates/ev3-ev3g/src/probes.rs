//! Probe set: tiny one-construct `.ev3` projects. Open each one in real EV3-G 1.4.5 and
//! report which open; a construct whose probe crashes EV3-G must not be used in big
//! programs (same bisection idea as `generated-block-xml.md` "Crash triage").

use crate::diagram::{self, CaseItem, Ids, Item, Node, Ref, Role, Scope, SwitchItem, Tag};
use crate::{export_ev3, project, ExportOptions};
use ev3_ir::*;
use std::io;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- tiny IR builders
pub(crate) fn n(v: f64) -> Expr {
    Expr::num(v)
}
pub(crate) fn v(name: &str) -> Expr {
    Expr::new(ExprKind::Var(name.into()))
}
pub(crate) fn txt(s: &str) -> Expr {
    Expr::new(ExprKind::Text(s.into()))
}
pub(crate) fn bin(op: BinOp, l: Expr, r: Expr) -> Expr {
    Expr::new(ExprKind::Binary {
        op,
        lhs: Box::new(l),
        rhs: Box::new(r),
    })
}
pub(crate) fn not(e: Expr) -> Expr {
    Expr::new(ExprKind::Unary {
        op: UnOp::Not,
        arg: Box::new(e),
    })
}
pub(crate) fn sen(s: SensorRead) -> Expr {
    Expr::new(ExprKind::Sensor(s))
}
pub(crate) fn f(func: MathFunc, args: Vec<Expr>) -> Expr {
    Expr::new(ExprKind::Func { func, args })
}
pub(crate) fn s(k: StmtKind) -> Stmt {
    Stmt::new(k)
}
pub(crate) fn set(name: &str, e: Expr) -> Stmt {
    s(StmtKind::Set {
        var: name.into(),
        value: e,
    })
}
pub(crate) fn text(e: Expr, x: f64, y: f64) -> Stmt {
    s(StmtKind::Screen(ScreenCmd::Text {
        value: e,
        x: n(x),
        y: n(y),
        font: 0,
        invert: false,
    }))
}
pub(crate) fn wait(sec: f64) -> Stmt {
    s(StmtKind::Wait(Wait::Seconds(n(sec))))
}
pub(crate) fn until(e: Expr) -> Stmt {
    s(StmtKind::Wait(Wait::Until(e)))
}
pub(crate) fn iff(c: Expr, t: Vec<Stmt>, e: Vec<Stmt>) -> Stmt {
    s(StmtKind::If {
        cond: c,
        then_body: t,
        else_body: e,
    })
}
pub(crate) fn tone(freq: f64, sec: f64, wait: bool) -> Stmt {
    s(StmtKind::Sound(SoundCmd::Tone {
        freq: n(freq),
        seconds: n(sec),
        volume: n(80.0),
        wait,
    }))
}
pub(crate) fn motor(kind: MotorKind, port: MotorPort, action: MotorAction) -> Stmt {
    s(StmtKind::Motor(MotorCmd { kind, port, action }))
}
pub(crate) fn mv(style: MoveStyle, action: MoveAction) -> Stmt {
    s(StmtKind::Move(MoveCmd {
        style,
        left: MotorPort::B,
        right: MotorPort::C,
        action,
    }))
}
pub(crate) fn prog(name: &str, vars: Vec<(&str, Literal)>, threads: Vec<Vec<Stmt>>) -> Program {
    let mut p = Program {
        images: vec![],
        name: name.into(),
        vars: vars
            .into_iter()
            .map(|(n, l)| VarDecl {
                id: BlockId(0),
                span: Span::default(),
                name: n.into(),
                init: l,
                comments: vec![],
            })
            .collect(),
        functions: vec![],
        threads: threads
            .into_iter()
            .map(|b| Thread {
                id: BlockId(0),
                span: Span::default(),
                body: b,
                comments: vec![],
            })
            .collect(),
        trailing_comments: vec![],
    };
    p.renumber();
    p
}

fn num0(name: &str) -> (&str, Literal) {
    (name, Literal::Number(0.0))
}

/// The probe programs (name, IR). The numeric-switch probe is built directly as a diagram.
pub fn probe_programs() -> Vec<(&'static str, Program)> {
    use MotorKind::*;
    use MotorPort::*;
    let mut out: Vec<(&'static str, Program)> = vec![];
    let mut add = |name: &'static str, p: Program| out.push((name, p));
    add(
        "constants",
        prog(
            "P",
            vec![],
            vec![vec![
                text(txt("PROBE 1"), 0.0, 0.0),
                motor(
                    Large,
                    B,
                    MotorAction::OnFor {
                        power: n(50.0),
                        amount: n(1.0),
                        unit: Unit::Rotations,
                        brake: true,
                    },
                ),
                tone(440.0, 0.2, true),
                wait(1.0),
            ]],
        ),
    );
    add(
        "math_wired",
        prog(
            "P",
            vec![("x", Literal::Number(3.0)), num0("y")],
            vec![vec![
                set(
                    "y",
                    bin(BinOp::Add, bin(BinOp::Mul, v("x"), n(2.0)), n(1.0)),
                ),
                text(v("y"), 0.0, 0.0),
                wait(2.0),
            ]],
        ),
    );
    add(
        "fan_out",
        prog(
            "P",
            vec![("x", Literal::Number(40.0))],
            vec![vec![
                s(StmtKind::Screen(ScreenCmd::Line {
                    x1: v("x"),
                    y1: n(0.0),
                    x2: v("x"),
                    y2: n(100.0),
                    invert: false,
                })),
                text(v("x"), 0.0, 0.0),
                wait(2.0),
            ]],
        ),
    );
    add(
        "logic_switch",
        prog(
            "P",
            vec![("flag", Literal::Bool(true))],
            vec![vec![
                iff(
                    v("flag"),
                    vec![text(txt("TRUE"), 0.0, 0.0)],
                    vec![text(txt("FALSE"), 0.0, 0.0)],
                ),
                wait(2.0),
            ]],
        ),
    );
    add(
        "nested_switch",
        prog(
            "P",
            vec![("x", Literal::Number(2.0))],
            vec![vec![
                iff(
                    bin(BinOp::Eq, v("x"), n(1.0)),
                    vec![text(txt("ONE"), 0.0, 0.0)],
                    vec![iff(
                        bin(BinOp::Eq, v("x"), n(2.0)),
                        vec![text(txt("TWO"), 0.0, 0.0)],
                        vec![text(txt("OTHER"), 0.0, 0.0)],
                    )],
                ),
                wait(2.0),
            ]],
        ),
    );
    add(
        "loop_logic_stop",
        prog(
            "P",
            vec![num0("x")],
            vec![vec![
                s(StmtKind::Forever {
                    body: vec![
                        set("x", bin(BinOp::Add, v("x"), n(1.0))),
                        text(v("x"), 0.0, 0.0),
                        wait(0.2),
                        iff(
                            bin(BinOp::Gt, v("x"), n(5.0)),
                            vec![s(StmtKind::Break)],
                            vec![],
                        ),
                    ],
                }),
                tone(880.0, 0.2, true),
            ]],
        ),
    );
    add(
        "count_loop",
        prog(
            "P",
            vec![],
            vec![vec![s(StmtKind::Repeat {
                count: n(3.0),
                body: vec![tone(440.0, 0.2, true), wait(0.2)],
            })]],
        ),
    );
    add(
        "loop_interrupt",
        prog(
            "P",
            vec![num0("x")],
            vec![vec![
                s(StmtKind::Forever {
                    body: vec![
                        set("x", bin(BinOp::Add, v("x"), n(1.0))),
                        iff(
                            bin(BinOp::Gt, v("x"), n(3.0)),
                            vec![s(StmtKind::Break)],
                            vec![],
                        ),
                        tone(440.0, 0.1, true),
                    ],
                }),
                text(txt("DONE"), 0.0, 0.0),
                wait(2.0),
            ]],
        ),
    );
    add(
        "wait_time",
        prog(
            "P",
            vec![],
            vec![vec![text(txt("WAIT 2 S"), 0.0, 0.0), wait(2.0)]],
        ),
    );
    add(
        "wait_touch",
        prog(
            "P",
            vec![],
            vec![vec![
                text(txt("PRESS TOUCH 1"), 0.0, 0.0),
                until(sen(SensorRead::Touch(1))),
            ]],
        ),
    );
    add(
        "wait_button",
        prog(
            "P",
            vec![],
            vec![vec![
                text(txt("PRESS CENTER"), 0.0, 0.0),
                until(sen(SensorRead::Button(Button::Center))),
                until(not(sen(SensorRead::Button(Button::Center)))),
            ]],
        ),
    );
    add(
        "display",
        prog(
            "P",
            vec![("x", Literal::Number(7.0))],
            vec![vec![
                s(StmtKind::Screen(ScreenCmd::Clear)),
                text(txt("TEXT"), 0.0, 0.0),
                text(v("x"), 0.0, 20.0),
                s(StmtKind::Screen(ScreenCmd::Text {
                    value: txt("BIG"),
                    x: n(80.0),
                    y: n(0.0),
                    font: 2,
                    invert: false,
                })),
                s(StmtKind::Screen(ScreenCmd::Line {
                    x1: n(0.0),
                    y1: n(40.0),
                    x2: n(177.0),
                    y2: n(40.0),
                    invert: false,
                })),
                s(StmtKind::Screen(ScreenCmd::Rect {
                    x: n(10.0),
                    y: n(50.0),
                    w: n(30.0),
                    h: n(20.0),
                    style: DrawStyle {
                        invert: false,
                        fill: true,
                    },
                })),
                s(StmtKind::Screen(ScreenCmd::Circle {
                    x: n(100.0),
                    y: n(80.0),
                    r: n(15.0),
                    style: DrawStyle {
                        invert: false,
                        fill: false,
                    },
                })),
                s(StmtKind::Screen(ScreenCmd::Pixel {
                    x: n(150.0),
                    y: n(100.0),
                    invert: false,
                })),
                wait(1.0),
                s(StmtKind::Screen(ScreenCmd::Clear)),
                wait(1.0),
            ]],
        ),
    );
    add(
        "sound",
        prog(
            "P",
            vec![],
            vec![vec![
                tone(440.0, 0.3, true),
                tone(880.0, 1.0, false),
                wait(0.2),
                s(StmtKind::Sound(SoundCmd::Stop)),
            ]],
        ),
    );
    add(
        "light",
        prog(
            "P",
            vec![],
            vec![vec![
                s(StmtKind::Light {
                    color: Some(LightColor::Green),
                    pulse: true,
                }),
                wait(1.0),
                s(StmtKind::Light {
                    color: Some(LightColor::Red),
                    pulse: false,
                }),
                wait(1.0),
                s(StmtKind::Light {
                    color: None,
                    pulse: false,
                }),
            ]],
        ),
    );
    for (name, kind) in [("large_motor", Large), ("medium_motor", Medium)] {
        let port = if kind == Large { B } else { A };
        add(
            name,
            prog(
                "P",
                vec![],
                vec![vec![
                    motor(kind, port, MotorAction::On { power: n(50.0) }),
                    wait(0.5),
                    motor(kind, port, MotorAction::Off { brake: true }),
                    motor(
                        kind,
                        port,
                        MotorAction::OnFor {
                            power: n(50.0),
                            amount: n(180.0),
                            unit: Unit::Degrees,
                            brake: true,
                        },
                    ),
                    motor(
                        kind,
                        port,
                        MotorAction::OnFor {
                            power: n(-50.0),
                            amount: n(0.5),
                            unit: Unit::Rotations,
                            brake: false,
                        },
                    ),
                    motor(
                        kind,
                        port,
                        MotorAction::OnFor {
                            power: n(30.0),
                            amount: n(0.5),
                            unit: Unit::Seconds,
                            brake: true,
                        },
                    ),
                    motor(kind, port, MotorAction::Raw { power: n(30.0) }),
                    wait(0.5),
                    motor(kind, port, MotorAction::Off { brake: false }),
                    motor(kind, port, MotorAction::ResetRotation),
                ]],
            ),
        );
    }
    for (name, style) in [
        ("move_tank", MoveStyle::Tank),
        ("move_steer", MoveStyle::Steer),
    ] {
        add(
            name,
            prog(
                "P",
                vec![],
                vec![vec![
                    mv(
                        style,
                        MoveAction::On {
                            a: n(30.0),
                            b: n(40.0),
                        },
                    ),
                    wait(0.5),
                    mv(style, MoveAction::Off { brake: true }),
                    mv(
                        style,
                        MoveAction::OnFor {
                            a: n(20.0),
                            b: n(40.0),
                            amount: n(360.0),
                            unit: Unit::Degrees,
                            brake: true,
                        },
                    ),
                    mv(
                        style,
                        MoveAction::OnFor {
                            a: n(20.0),
                            b: n(40.0),
                            amount: n(1.0),
                            unit: Unit::Rotations,
                            brake: true,
                        },
                    ),
                    mv(
                        style,
                        MoveAction::OnFor {
                            a: n(20.0),
                            b: n(40.0),
                            amount: n(1.0),
                            unit: Unit::Seconds,
                            brake: false,
                        },
                    ),
                    mv(style, MoveAction::Off { brake: false }),
                ]],
            ),
        );
    }
    let show = |reads: Vec<SensorRead>| -> Program {
        let mut body = vec![];
        for (i, r) in reads.into_iter().enumerate() {
            body.push(text(sen(r), 0.0, 12.0 * i as f64));
        }
        body.push(wait(3.0));
        prog("P", vec![], vec![body])
    };
    add(
        "sensor_color",
        show(vec![
            SensorRead::Color(3, ColorMode::Color),
            SensorRead::Color(3, ColorMode::Reflected),
            SensorRead::Color(3, ColorMode::Ambient),
        ]),
    );
    add(
        "sensor_ultrasonic",
        show(vec![
            SensorRead::Ultrasonic(4, UltrasonicMode::Cm),
            SensorRead::Ultrasonic(4, UltrasonicMode::Inches),
        ]),
    );
    let mut gyro = show(vec![
        SensorRead::Gyro(2, GyroMode::Angle),
        SensorRead::Gyro(2, GyroMode::Rate),
    ]);
    gyro.threads[0]
        .body
        .insert(0, s(StmtKind::GyroReset { port: 2 }));
    add("sensor_gyro", gyro);
    add(
        "sensor_infrared",
        show(vec![SensorRead::InfraredProximity(4)]),
    );
    add(
        "motor_reads",
        show(vec![
            SensorRead::Motor(B, MotorReading::Degrees),
            SensorRead::Motor(B, MotorReading::Rotations),
            SensorRead::Motor(B, MotorReading::Speed),
        ]),
    );
    let mut tb = show(vec![SensorRead::Timer(1), SensorRead::ButtonId]);
    tb.threads[0]
        .body
        .insert(0, s(StmtKind::TimerReset { timer: 1 }));
    add("timer_buttons", tb);
    add(
        "variables",
        prog(
            "P",
            vec![
                ("num", Literal::Number(1.5)),
                ("flag", Literal::Bool(true)),
                ("label", Literal::Text("HI".into())),
                ("arr", Literal::NumberArray(vec![1.0, 2.0, 3.0])),
            ],
            vec![vec![
                set("num", bin(BinOp::Add, v("num"), n(1.0))),
                set("flag", not(v("flag"))),
                set("label", txt("HELLO")),
                text(v("num"), 0.0, 0.0),
                text(v("label"), 0.0, 12.0),
                iff(
                    v("flag"),
                    vec![text(txt("T"), 0.0, 24.0)],
                    vec![text(txt("F"), 0.0, 24.0)],
                ),
                wait(2.0),
            ]],
        ),
    );
    add(
        "arrays",
        prog(
            "P",
            vec![
                ("arr", Literal::NumberArray(vec![1.0, 2.0, 3.0])),
                num0("x"),
            ],
            vec![vec![
                set(
                    "x",
                    Expr::new(ExprKind::Index {
                        var: "arr".into(),
                        index: Box::new(n(1.0)),
                    }),
                ),
                s(StmtKind::SetIndex {
                    var: "arr".into(),
                    index: n(0.0),
                    value: bin(BinOp::Add, v("x"), n(10.0)),
                }),
                s(StmtKind::Append {
                    var: "arr".into(),
                    value: n(4.0),
                }),
                text(Expr::new(ExprKind::Length { var: "arr".into() }), 0.0, 0.0),
                text(
                    Expr::new(ExprKind::Index {
                        var: "arr".into(),
                        index: n(0.0).into(),
                    }),
                    0.0,
                    12.0,
                ),
                wait(2.0),
            ]],
        ),
    );
    add(
        "threads",
        prog(
            "P",
            vec![],
            vec![
                vec![s(StmtKind::Repeat {
                    count: n(3.0),
                    body: vec![tone(440.0, 0.2, true), wait(0.3)],
                })],
                vec![s(StmtKind::Repeat {
                    count: n(3.0),
                    body: vec![
                        s(StmtKind::Light {
                            color: Some(LightColor::Red),
                            pulse: false,
                        }),
                        wait(0.3),
                        s(StmtKind::Light {
                            color: None,
                            pulse: false,
                        }),
                        wait(0.3),
                    ],
                })],
            ],
        ),
    );
    add(
        "while_loop",
        prog(
            "P",
            vec![num0("x")],
            vec![vec![
                s(StmtKind::While {
                    cond: bin(BinOp::Lt, v("x"), n(5.0)),
                    body: vec![
                        set("x", bin(BinOp::Add, v("x"), n(1.0))),
                        tone(440.0, 0.1, true),
                    ],
                }),
                text(v("x"), 0.0, 0.0),
                wait(2.0),
            ]],
        ),
    );
    let waits: Vec<(&'static str, Expr)> = vec![
        (
            "wait_ultrasonic",
            bin(
                BinOp::Lt,
                sen(SensorRead::Ultrasonic(4, UltrasonicMode::Cm)),
                n(20.0),
            ),
        ),
        (
            "wait_color",
            bin(
                BinOp::Eq,
                sen(SensorRead::Color(3, ColorMode::Color)),
                n(5.0),
            ),
        ),
        (
            "wait_reflected",
            bin(
                BinOp::Gt,
                sen(SensorRead::Color(3, ColorMode::Reflected)),
                n(50.0),
            ),
        ),
        (
            "wait_gyro",
            bin(
                BinOp::Ge,
                sen(SensorRead::Gyro(2, GyroMode::Angle)),
                n(90.0),
            ),
        ),
        (
            "wait_timer",
            bin(BinOp::Gt, sen(SensorRead::Timer(1)), n(2.0)),
        ),
        (
            "wait_rotation",
            bin(
                BinOp::Gt,
                sen(SensorRead::Motor(B, MotorReading::Degrees)),
                n(360.0),
            ),
        ),
        (
            "wait_infrared",
            bin(BinOp::Lt, sen(SensorRead::InfraredProximity(4)), n(30.0)),
        ),
        (
            "wait_logic",
            bin(
                BinOp::And,
                sen(SensorRead::Touch(1)),
                sen(SensorRead::Button(Button::Center)),
            ),
        ),
    ];
    for (name, c) in waits {
        add(
            name,
            prog(
                "P",
                vec![],
                vec![vec![
                    text(txt(name), 0.0, 0.0),
                    until(c),
                    tone(880.0, 0.2, true),
                ]],
            ),
        );
    }
    add(
        "text_merge",
        prog(
            "P",
            vec![
                ("score", Literal::Number(42.0)),
                ("label", Literal::Text(String::new())),
            ],
            vec![vec![
                set("label", bin(BinOp::Add, txt("Score: "), v("score"))),
                text(v("label"), 0.0, 0.0),
                text(bin(BinOp::Add, txt("x="), v("score")), 0.0, 12.0),
                wait(2.0),
            ]],
        ),
    );
    add(
        "stop_block",
        prog(
            "P",
            vec![],
            vec![vec![
                text(txt("TOUCH 1 = STOP"), 0.0, 0.0),
                wait(1.0),
                iff(sen(SensorRead::Touch(1)), vec![s(StmtKind::Stop)], vec![]),
                tone(440.0, 0.2, true),
                s(StmtKind::Stop),
            ]],
        ),
    );
    add(
        "sensor_switch",
        prog(
            "P",
            vec![],
            vec![vec![
                iff(
                    sen(SensorRead::Touch(1)),
                    vec![text(txt("TOUCH"), 0.0, 0.0)],
                    vec![text(txt("NO TOUCH"), 0.0, 0.0)],
                ),
                iff(
                    bin(
                        BinOp::Lt,
                        sen(SensorRead::Ultrasonic(4, UltrasonicMode::Cm)),
                        n(20.0),
                    ),
                    vec![text(txt("NEAR"), 0.0, 12.0)],
                    vec![text(txt("FAR"), 0.0, 12.0)],
                ),
                wait(2.0),
            ]],
        ),
    );
    add(
        "compare_logic",
        prog(
            "P",
            vec![
                ("x", Literal::Number(3.0)),
                ("a", Literal::Bool(true)),
                ("r", Literal::Bool(false)),
            ],
            vec![vec![
                set(
                    "r",
                    bin(
                        BinOp::And,
                        bin(BinOp::Lt, v("x"), n(5.0)),
                        bin(BinOp::Le, v("x"), n(5.0)),
                    ),
                ),
                set(
                    "r",
                    bin(
                        BinOp::Or,
                        bin(BinOp::Gt, v("x"), n(5.0)),
                        bin(BinOp::Ge, v("x"), n(5.0)),
                    ),
                ),
                set(
                    "r",
                    bin(
                        BinOp::Or,
                        bin(BinOp::Eq, v("x"), n(3.0)),
                        bin(BinOp::Ne, v("x"), n(3.0)),
                    ),
                ),
                set("r", not(bin(BinOp::Eq, v("a"), v("r")))),
                iff(v("r"), vec![text(txt("R"), 0.0, 0.0)], vec![]),
                wait(2.0),
            ]],
        ),
    );
    add(
        "random",
        prog(
            "P",
            vec![],
            vec![vec![
                text(f(MathFunc::Random, vec![n(1.0), n(6.0)]), 0.0, 0.0),
                wait(2.0),
            ]],
        ),
    );
    let mut mb = prog(
        "P",
        vec![num0("x")],
        vec![vec![
            s(StmtKind::Call {
                name: "beep".into(),
                args: vec![n(440.0)],
            }),
            s(StmtKind::Call {
                name: "beep".into(),
                args: vec![n(660.0)],
            }),
        ]],
    );
    mb.functions.push(Function {
        id: BlockId(0),
        span: Span::default(),
        name: "beep".into(),
        params: vec![Param {
            name: "hz".into(),
            ty: Type::Number,
        }],
        body: vec![s(StmtKind::Sound(SoundCmd::Tone {
            freq: v("hz"),
            seconds: n(0.2),
            volume: n(80.0),
            wait: true,
        }))],
        comments: vec![],
    });
    mb.renumber();
    add("my_block_inlined", mb);
    add(
        "repeat_variable",
        prog(
            "P",
            vec![("times", Literal::Number(2.0))],
            vec![vec![s(StmtKind::Repeat {
                count: v("times"),
                body: vec![tone(440.0, 0.2, true), wait(0.2)],
            })]],
        ),
    );
    add(
        "touch_value",
        prog(
            "P",
            vec![("t", Literal::Bool(false))],
            vec![vec![
                wait(1.0),
                set("t", sen(SensorRead::Touch(1))),
                iff(
                    v("t"),
                    vec![text(txt("PRESSED"), 0.0, 0.0)],
                    vec![text(txt("RELEASED"), 0.0, 0.0)],
                ),
                wait(2.0),
            ]],
        ),
    );
    add(
        "loop_sensor_stop",
        prog(
            "P",
            vec![],
            vec![vec![
                s(StmtKind::Forever {
                    body: vec![
                        tone(440.0, 0.05, true),
                        wait(0.3),
                        iff(
                            sen(SensorRead::Button(Button::Center)),
                            vec![s(StmtKind::Break)],
                            vec![],
                        ),
                    ],
                }),
                s(StmtKind::Forever {
                    body: vec![
                        wait(0.1),
                        iff(
                            bin(
                                BinOp::Lt,
                                sen(SensorRead::Ultrasonic(4, UltrasonicMode::Cm)),
                                n(20.0),
                            ),
                            vec![s(StmtKind::Break)],
                            vec![],
                        ),
                    ],
                }),
            ]],
        ),
    );
    out
}

/// Numeric switch probe: Number variable → CaseSelector_Numeric with cases 0, 1, 2.
fn numeric_switch_probe() -> Result<Vec<u8>, String> {
    let mut ids = Ids::new();
    let mut chain = Scope::default();
    let mut get = Node::new(
        ids.node(),
        Tag::Method,
        Role::Normal,
        "X3\\.Lib:GlobalGetSingle",
    );
    get.set("name", "x");
    let gi = chain.push(Item::Block(get));
    let mut cases = vec![];
    for (k, label) in ["ZERO", "ONE", "TWO"].iter().enumerate() {
        let mut body = Scope::default();
        let mut t = Node::new(ids.node(), Tag::Method, Role::Normal, "DisplayString\\.vix");
        t.set("Text", *label);
        body.push(Item::Block(t));
        cases.push(CaseItem {
            id: ids.case(),
            pattern: k.to_string(),
            body,
        });
    }
    let sw = SwitchItem {
        id: ids.node(),
        selector: Node::new(
            ids.node(),
            Tag::Paired,
            Role::Selector,
            "CaseSelector_Numeric\\.vix",
        ),
        data_type: "Int32",
        cases,
        default: 0,
        x: 0,
        case_w: 0,
        case_h: vec![],
        seq_out: None,
    };
    let si = chain.push(Item::Switch(Box::new(sw)));
    chain.connect((Ref::Item(gi), "valueOut"), (Ref::Item(si), "Number"));
    let mut w = Node::new(ids.node(), Tag::Wait, Role::Normal, "TimeCompare\\.vix");
    w.set("How\\ Long", "2");
    chain.push(Item::Block(w));
    let start = Node::new(
        "n1".into(),
        Tag::Start,
        Role::Start,
        "X3\\.Lib:StartBlockTest",
    );
    let mut threads = vec![diagram::Thread { start, chain }];
    let lines = diagram::render_root(&mut threads, &mut ids);
    let xml = project::program_file(lines);
    let proj = project::project_file(
        &["Program.ev3p".to_string()],
        &[("x".to_string(), "X3Numeric".to_string())],
    );
    project::write_zip(&[
        ("___CopyrightYear".into(), b"2018".to_vec()),
        ("___ProjectTitle".into(), b"Probe".to_vec()),
        ("Program.ev3p".into(), xml.into_bytes()),
        ("Project.lvprojx".into(), proj.into_bytes()),
    ])
}

/// All probe files: (file name, `.ev3` bytes).
pub fn probe_files() -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = vec![];
    let mut k = 1;
    out.push((
        format!("probe_{k:02}_numeric_switch.ev3"),
        numeric_switch_probe()?,
    ));
    for (name, p) in probe_programs() {
        k += 1;
        let opts = ExportOptions {
            project_title: format!("Probe{k:02}"),
            ..ExportOptions::default()
        };
        let e = export_ev3(&p, &opts).map_err(|e| format!("{name}: {e}"))?;
        out.push((format!("probe_{k:02}_{name}.ev3"), e.bytes));
    }
    Ok(out)
}

/// Writes the probe set into `dir` (created if missing) and returns the written paths.
pub fn write_probe_set(dir: &Path) -> io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let files = probe_files().map_err(io::Error::other)?;
    let mut paths = vec![];
    for (name, bytes) in files {
        let p = dir.join(name);
        std::fs::write(&p, bytes)?;
        paths.push(p);
    }
    Ok(paths)
}
