use super::*;
use crate::catalog::{Arg, MESSAGES, SPECS};
use ev3_ir::*;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};

fn example(name: &str) -> String {
    let path = format!("{}/../../examples/{name}.ev3s", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn parse(src: &str) -> Program {
    ev3_lang::parse(src).unwrap_or_else(|d| panic!("parse errors: {d:?}"))
}

const EXAMPLES: [&str; 4] = ["hello", "motor_touch", "dino", "fishing"];

/// Text exercising (almost) every construct; `every_construct()` adds what text cannot express.
const ALL_TEXT: &str = r#"# number variable
var a = 1
#
var t = "say \"hi\"\nnext"
var flag = True
var xs = [1, 2.5, -3]
var none = []
var neg = -4

# block with params
# second line
def show(n, label: text, on: bool):
    screen.text(label + n, 0, 0, font=1, invert=True)
    n = n + 1
    label = label + "!"
    if on:
        sound.tone(440, 0.1, volume=50, wait=False)

def nothing():
    pass

#
thread:
    forever:
        light.green(pulse=True)
        wait 1
    stop
    break

thread:
    light.off()

# main program
screen.clear()
a = a + 1
a = a + -3
t = t + "x"
xs[0] = 5
xs.append(len(xs))
a = xs[1] * 2
if touch(1).pressed:
    motor.B.on(50)
elif button.center:
    medium.A.raw(-30)
elif color(3).color == 5:
    motor.C.on_for_degrees(50, 360, brake=False)
else:
    motor.D.on_for_rotations(-20, 1.5)
if flag:
    pass
motor.B.on_for_seconds(30, 2)
motor.B.off()
motor.B.coast()
medium.A.reset()
tank.BC.on(50, 40)
tank.BC.on_for_degrees(50, 40, 720)
tank.BC.off()
tank.BC.coast()
steer.BC.on(-20, 60)
steer.BC.on_for_seconds(10, 60, 2, brake=False)
steer.BC.off()
steer.BC.coast()
repeat 3:
    wait 0.5
while not flag:
    flag = ultrasonic(4).cm < 10 or ultrasonic(4).inches >= 2
repeat until gyro(2).angle > 90 and gyro(2).rate <= 5:
    break
wait until infrared(4).proximity != 50
screen.text(color(3).reflected + color(3).ambient, 10, 20, font=2)
screen.line(0, 0, 177, 127, invert=True)
screen.rect(1, 2, 3, 4, fill=True)
screen.rect(1, 2, 3, 4, invert=True)
screen.circle(50, 50, 10, fill=True, invert=True)
screen.pixel(5, 5)
screen.update()
sound.tone(880, 0.25)
sound.stop()
light.red()
light.orange(pulse=True)
light.off()
timer(2).reset()
gyro(2).reset()
a = timer(2) + button.id + motor.B.degrees + motor.C.rotations + medium.A.speed
a = abs(-2) + sqrt(4) + floor(1.5) + ceil(1.5) + round(1.5) + sin(30) + cos(30) + tan(30) + asin(0.5) + acos(0.5) + atan(1) + ln(2) + log(100)
a = min(1, 2) + max(3, 4) + random(1, 6)
a = -(3) + -a + 2 ** 3 - 7 % 3 / 2
flag = button.up or button.down or button.left or button.right or button.back or button.any
flag = 1 <= 2 and 2 > 1 and 3 != 4 and "a" == t
show(a, "lbl", True)
show(-1, t + "?", flag)
nothing()
t = "line1\nline2 \"q\" \\ back"
t = ""
forever:
    pass
stop
a = 2
# trailing comment
"#;

fn every_construct() -> Program {
    let mut p = parse(ALL_TEXT);
    p.name = "Every construct".into();
    p.images.push(ImageDecl::from_literal("pic", "3x2:1,1,1,3").unwrap());
    p.threads[0].comments = vec!["main comment".into(), "".into()];
    let extra = vec![
        StmtKind::Unsupported { target: "SomeBlock.vix".into(), xml: "<Block Id=\"n1\">\n  <x a='1'/>\n</Block>".into() },
        StmtKind::Light { color: None, pulse: true },
        StmtKind::Comment("a \"quoted\" note".into()),
        StmtKind::Comment(String::new()),
        StmtKind::Screen(ScreenCmd::Text {
            value: Expr::new(ExprKind::Sensor(SensorRead::Touch(9))),
            x: Expr::new(ExprKind::Unary { op: UnOp::Not, arg: Box::new(Expr::num(1.0)) }),
            y: Expr::new(ExprKind::Sensor(SensorRead::Timer(12))),
            font: 7,
            invert: false,
        }),
        StmtKind::Screen(ScreenCmd::Image { name: "pic".into(), x: Expr::num(4.0), y: Expr::new(ExprKind::Var("a".into())), invert: true }),
        StmtKind::TimerReset { timer: 0 },
        StmtKind::Call { name: "undefined_block".into(), args: vec![Expr::num(1.0), Expr::new(ExprKind::Text("x".into()))] },
        StmtKind::Wait(Wait::Until(Expr::num(1.0))),
        StmtKind::Set { var: "a".into(), value: Expr::new(ExprKind::Bool(false)) },
        StmtKind::Repeat { count: Expr::new(ExprKind::Text("3".into())), body: vec![] },
    ];
    for k in extra {
        p.threads[0].body.insert(0, Stmt::new(k));
    }
    p.renumber();
    p
}

fn roundtrip(p: &Program) -> FromBlocks {
    let doc = program_to_blocks(p, None);
    // through JSON text, like the GUI
    let text = serde_json::to_string(&doc).unwrap();
    let doc2: BlocksDoc = serde_json::from_str(&text).unwrap();
    assert_eq!(doc, doc2, "BlocksDoc JSON round trip");
    let fb = blocks_to_program(&doc2);
    assert_eq!(fb.program.normalized(), p.normalized(), "IR round trip of {}", p.name);
    assert!(fb.diagnostics.is_empty(), "unexpected block diagnostics: {:?}", fb.diagnostics);
    fb
}

#[test]
fn examples_round_trip() {
    for name in EXAMPLES {
        let p = parse(&example(name));
        let fb = roundtrip(&p);
        // text is unchanged too
        assert_eq!(ev3_lang::print(&fb.program), ev3_lang::print(&p), "{name}");
    }
}

#[test]
fn every_construct_round_trips() {
    let p = every_construct();
    roundtrip(&p);
    // it really uses the blocks we think it uses
    let doc = program_to_blocks(&p, None);
    let types = block_types(&doc.workspace);
    for t in [
        "ev3_change", "ev3_set", "ev3_join", "ev3_if_else", "ev3_unsupported", "ev3_call", "ev3_negate", "ev3_not",
        "ev3_minmax", "ev3_random", "ev3_math", "ev3_list_item", "ev3_list_length", "ev3_list_set", "ev3_list_append",
        "ev3_decl_list", "ev3_decl_bool", "ev3_decl_text", "ev3_decl_number", "ev3_thread", "ev3_def", "ev3_vars",
    ] {
        assert!(types.contains(t), "{t} not used");
    }
}

#[test]
fn every_ir_variant_is_representable() {
    // Every block type that is not a hat/declaration/literal shows up in the every-construct
    // program, i.e. every StmtKind/ExprKind/SensorRead/MathFunc variant has been converted.
    let p = every_construct();
    let types = block_types(&program_to_blocks(&p, None).workspace);
    for s in SPECS {
        assert!(types.contains(s.ty) || s.ty == "ev3_text" || s.ty == "ev3_number", "{} never produced", s.ty);
    }
    let mut funcs = BTreeSet::new();
    let mut walk = |e: &Expr| {
        if let ExprKind::Func { func, .. } = &e.kind {
            funcs.insert(func.name());
        }
    };
    for t in &p.threads {
        visit::walk_stmts(&t.body, &mut |s| {
            for e in visit::stmt_exprs(&s.kind) {
                visit::walk_expr(e, &mut walk);
            }
        });
    }
    assert_eq!(funcs.len(), MathFunc::ALL.len(), "{funcs:?}");
}

fn block_types(v: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    fn walk(v: &Value, out: &mut BTreeSet<String>) {
        match v {
            Value::Object(m) => {
                if let Some(Value::String(t)) = m.get("type") {
                    out.insert(t.clone());
                }
                for (k, x) in m {
                    // extraState holds data (e.g. call parameters with a "type"), not blocks
                    if k != "extraState" {
                        walk(x, out);
                    }
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    walk(v, &mut out);
    out
}

fn block_ids_in(v: &Value) -> HashSet<String> {
    let mut out = HashSet::new();
    fn walk(v: &Value, out: &mut HashSet<String>) {
        match v {
            Value::Object(m) => {
                if let (Some(Value::String(_)), Some(Value::String(id))) = (m.get("type"), m.get("id")) {
                    assert!(out.insert(id.clone()), "duplicate block id {id}");
                }
                for x in m.values() {
                    walk(x, out);
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    walk(v, &mut out);
    out
}

fn depth(v: &Value) -> usize {
    match v {
        Value::Object(m) => 1 + m.values().map(depth).max().unwrap_or(0),
        Value::Array(a) => 1 + a.iter().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

#[test]
fn deep_documents_deserialize() {
    // 150 chained statements nest deeper than serde_json's default recursion limit (128)
    let src: String = (0..150).map(|i| format!("wait {i}\n")).collect();
    let p = parse(&src);
    let doc = program_to_blocks(&p, None);
    let d = depth(&doc.workspace);
    assert!(d > 128, "{d} levels; the recursion-limit workaround is needed");
    let text = serde_json::to_string(&doc).unwrap();
    assert!(serde_json::from_str::<Value>(&text).is_err(), "plain serde_json hits its recursion limit");
    let back: BlocksDoc = serde_json::from_str(&text).unwrap();
    assert_eq!(back, doc);
    // also through serde_json::Value
    let v = serde_json::to_value(&doc).unwrap();
    let back2: BlocksDoc = serde_json::from_value(v).unwrap();
    assert_eq!(back2, doc);
}

#[test]
fn ids_are_unique_and_mapped() {
    for p in [every_construct(), parse(&example("fishing"))] {
        let (doc, map) = program_to_blocks_mapped(&p, None);
        let ids = block_ids_in(&doc.workspace);
        let max = p.max_id().0;
        let mapped: HashSet<u32> = map.iter().map(|m| m.0).collect();
        for id in 1..=max {
            assert!(mapped.contains(&id), "IR id {id} has no block");
        }
        for (_, b) in &map {
            assert!(ids.contains(b), "{b} is not in the workspace");
        }
        // blocks -> IR: every node maps to an existing block
        let fb = blocks_to_program(&doc);
        let back: HashSet<u32> = fb.id_map.iter().map(|m| m.0).collect();
        for id in 1..=fb.program.max_id().0 {
            assert!(back.contains(&id), "renumbered id {id} not mapped");
        }
        for (_, b) in &fb.id_map {
            assert!(ids.contains(b), "{b} is not in the workspace");
        }
        // ids from text are kept: b<id> for statements
        assert_eq!(map.iter().find(|m| m.0 == p.threads[0].id.0).unwrap().1, format!("b{}", p.threads[0].id.0));
    }
}

#[test]
fn change_block_maps_three_nodes() {
    let p = parse("var a = 0\na = a + 2\n");
    let (doc, map) = program_to_blocks_mapped(&p, None);
    let main = &doc.workspace["blocks"]["blocks"][1];
    let set = &main["next"]["block"];
    assert_eq!(set["type"], "ev3_change");
    let sid = set["id"].as_str().unwrap();
    let n = map.iter().filter(|m| m.1 == sid).count();
    assert_eq!(n, 3, "Set, Binary and Var -> the change block: {map:?}");
    // a text variable is not "changed"
    let p = parse("var s = \"a\"\ns = s + \"b\"\n");
    let doc = program_to_blocks(&p, None);
    assert_eq!(doc.workspace["blocks"]["blocks"][1]["next"]["block"]["type"], "ev3_set");
}

#[test]
fn renumbers_bad_ids() {
    let mut p = Program::default();
    p.threads[0].body = vec![Stmt::new(StmtKind::Break), Stmt::new(StmtKind::Stop)];
    let doc = program_to_blocks(&p, None);
    block_ids_in(&doc.workspace); // panics on duplicates
    assert_eq!(blocks_to_program(&doc).program.normalized(), p.normalized());
}

#[test]
fn empty_program_has_a_main_hat() {
    let p = parse("");
    let doc = program_to_blocks(&p, None);
    let tops = doc.workspace["blocks"]["blocks"].as_array().unwrap();
    assert_eq!(tops.len(), 1);
    assert_eq!(tops[0]["type"], "ev3_main");
    assert!(tops[0].get("next").is_none());
    let fb = blocks_to_program(&doc);
    assert_eq!(fb.program.normalized(), p.normalized());
    // an empty workspace (as Blockly saves it) is the empty program
    let empty = BlocksDoc { name: "x".into(), trailing_comments: vec![], workspace: json!({}) };
    let fb = blocks_to_program(&empty);
    assert_eq!(fb.program.threads.len(), 1);
    assert!(fb.program.threads[0].body.is_empty());
}

#[test]
fn layout_round_trips() {
    let p = every_construct();
    let mut layout = Layout::default();
    layout.stacks.insert("main".into(), Pos { x: 400.0, y: 20.0 });
    layout.stacks.insert("vars".into(), Pos { x: 10.0, y: 10.0 });
    layout.stacks.insert("thread:2".into(), Pos { x: 900.0, y: 30.0 });
    layout.stacks.insert("def:show".into(), Pos { x: 15.0, y: 600.0 });
    let doc = program_to_blocks(&p, Some(&layout));
    let fb = blocks_to_program(&doc);
    for (k, v) in &layout.stacks {
        assert_eq!(fb.layout.stacks.get(k), Some(v), "{k}");
    }
    // stacks without a stored position were placed to the right of the stored ones
    let t1 = fb.layout.stacks["thread:1"];
    assert!(t1.x > 900.0, "{t1:?}");
    assert_eq!(fb.layout.stacks.len(), 6, "{:?}", fb.layout.stacks.keys());
    // feeding the extracted layout back reproduces every position
    let doc2 = program_to_blocks(&fb.program, Some(&fb.layout));
    assert_eq!(blocks_to_program(&doc2).layout, fb.layout);
}

#[test]
fn collapsed_stacks_round_trip() {
    let p = every_construct();
    // nothing collapsed: the layout's JSON has no such entry (older layout files stay the same)
    let plain = blocks_to_program(&program_to_blocks(&p, None)).layout;
    assert!(plain.collapsed.is_empty());
    assert!(!serde_json::to_string(&plain).unwrap().contains("collapsed"));
    let old: Layout = serde_json::from_str(r#"{"stacks":{}}"#).unwrap();
    assert!(old.collapsed.is_empty());

    let mut layout = plain.clone();
    for k in ["main", "vars", "thread:1", "def:show"] {
        layout.collapsed.insert(k.into());
    }
    layout.collapsed.insert("def:gone".into()); // a block that no longer exists
    let doc = program_to_blocks(&p, Some(&layout));
    let tops = doc.workspace["blocks"]["blocks"].as_array().unwrap();
    let n = tops.iter().filter(|b| b["collapsed"] == true).count();
    assert_eq!(n, 4);
    // only the tops carry the flag
    assert_eq!(serde_json::to_string(&doc.workspace).unwrap().matches("\"collapsed\"").count(), 4);
    let fb = blocks_to_program(&doc);
    let keys: Vec<&str> = fb.layout.collapsed.iter().map(String::as_str).collect();
    assert_eq!(keys, ["def:show", "main", "thread:1", "vars"]);
    assert_eq!(fb.layout.stacks, plain.stacks);
    // the program is the same collapsed or not
    assert_eq!(ev3_lang::print(&fb.program), ev3_lang::print(&blocks_to_program(&program_to_blocks(&p, None)).program));
}

#[test]
fn auto_layout_does_not_overlap() {
    let p = every_construct();
    let doc = program_to_blocks(&p, None);
    let tops = doc.workspace["blocks"]["blocks"].as_array().unwrap();
    let xs: Vec<(f64, f64)> = tops.iter().map(|b| (b["x"].as_f64().unwrap(), b["y"].as_f64().unwrap())).collect();
    let set: HashSet<String> = xs.iter().map(|p| format!("{p:?}")).collect();
    assert_eq!(set.len(), xs.len(), "two stacks at the same place: {xs:?}");
    // main is right of the vars/defs column
    let main = tops.iter().find(|b| b["type"] == "ev3_main").unwrap();
    let vars = tops.iter().find(|b| b["type"] == "ev3_vars").unwrap();
    assert!(main["x"].as_f64() > vars["x"].as_f64());
}

#[test]
fn extra_main_hats_become_threads_and_loose_blocks_warn() {
    let p = parse("motor.B.on(10)\n");
    let doc = program_to_blocks(&p, None);
    let mut ws = doc.workspace.clone();
    let tops = ws["blocks"]["blocks"].as_array_mut().unwrap();
    tops.push(json!({"type": "ev3_thread", "id": "t1", "x": 0, "y": 0,
        "next": {"block": {"type": "ev3_break", "id": "k1"}}}));
    tops.push(json!({"type": "ev3_main", "id": "m2", "x": 5, "y": 6,
        "next": {"block": {"type": "ev3_stop", "id": "s1"}}}));
    tops.push(json!({"type": "ev3_wait", "id": "loose1", "x": 9, "y": 9}));
    tops.push(json!({"type": "ev3_decl_number", "id": "loose2", "fields": {"NAME": "q", "VALUE": 1}}));
    let fb = blocks_to_program(&BlocksDoc { workspace: ws, ..doc });
    assert_eq!(fb.program.threads.len(), 3);
    assert!(matches!(fb.program.threads[1].body[0].kind, StmtKind::Break));
    assert!(matches!(fb.program.threads[2].body[0].kind, StmtKind::Stop));
    assert_eq!(fb.layout.stacks["thread:2"], Pos { x: 5.0, y: 6.0 });
    let loose: Vec<_> = fb.diagnostics.iter().filter(|d| d.key == "blocks.loose").map(|d| d.block_id.as_str()).collect();
    assert_eq!(loose, vec!["loose1", "loose2"]);
    assert!(fb.diagnostics.iter().all(|d| d.severity == "warning"));
}

#[test]
fn block_problems_are_reported() {
    let ws = json!({"blocks": {"languageVersion": 0, "blocks": [
        {"type": "ev3_vars", "id": "v", "x": 0, "y": 0, "next": {"block":
            {"type": "ev3_decl_list", "id": "d1", "fields": {"NAME": "my list", "VALUE": "1, x"},
             "next": {"block": {"type": "ev3_decl_number", "id": "d2", "fields": {"NAME": "if", "VALUE": "abc"},
             "next": {"block": {"type": "ev3_decl_list", "id": "d3", "fields": {"NAME": "ok", "VALUE": "[1，2]"}}}}}}}},
        {"type": "ev3_def", "id": "f", "fields": {"NAME": "f", "PARAMS": "a, b: banana"}},
        {"type": "ev3_def", "id": "g", "fields": {"NAME": "g", "PARAMS": "a，b：文字, c: bool"}},
        {"type": "ev3_main", "id": "m", "next": {"block":
            {"type": "ev3_if", "id": "i1", "next": {"block":
            {"type": "ev3_set", "id": "s1", "fields": {"VAR": ""}, "inputs": {"VALUE": {"block": {"type": "ev3_stop", "id": "x"}}},
             "next": {"block": {"type": "ev3_motor_on", "id": "mo", "fields": {"KIND": "HUGE", "PORT": "B"},
                "icons": {"comment": {"text": "hi"}}}}}}}}}
    ]}});
    let fb = blocks_to_program(&BlocksDoc { name: "p".into(), trailing_comments: vec![], workspace: ws });
    let got: Vec<(String, String)> = fb.diagnostics.iter().map(|d| (d.block_id.clone(), d.key.clone())).collect();
    let want = [
        ("d1", "blocks.bad_name"),
        ("d1", "blocks.bad_list"),
        ("d2", "blocks.bad_name"),
        ("d2", "blocks.bad_number"),
        ("f", "blocks.bad_params"),
        ("i1", "blocks.empty_input"),
        ("s1", "blocks.empty_name"),
        ("x", "blocks.misplaced"),
        ("mo", "blocks.comment_ignored"),
        ("mo", "blocks.bad_field"),
        ("mo", "blocks.empty_input"),
    ];
    let want: Vec<(String, String)> = want.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    assert_eq!(got, want);
    let p = &fb.program;
    assert_eq!(p.vars[0].name, "my_list");
    assert_eq!(p.vars[1].name, "if_");
    assert_eq!(p.vars[2].init, Literal::NumberArray(vec![1.0, 2.0]));
    assert_eq!(p.functions[1].params.len(), 3);
    assert_eq!(p.functions[1].params[1].ty, Type::Text);
    // defaults for empty inputs keep the program printable/parsable
    let text = ev3_lang::print(p);
    ev3_lang::parse(&text).unwrap_or_else(|d| panic!("{text}\n{d:?}"));
    assert!(text.contains("if False:"), "{text}");
    assert!(text.contains("_ = 0"), "{text}");
    assert!(text.contains("motor.B.on(50)"), "{text}");
}

#[test]
fn diag_messages_render() {
    let d = BlockDiag {
        block_id: "b1".into(),
        severity: "error".into(),
        key: "blocks.bad_name".into(),
        args: vec![("name".into(), "my list".into())],
    };
    assert!(block_diag_message(&d, Lang::ZhHant).contains("「my list」"));
    assert!(block_diag_message(&d, Lang::En).starts_with("'my list' cannot"));
    let unknown = BlockDiag { key: "nope".into(), args: vec![], ..d };
    assert_eq!(block_diag_message(&unknown, Lang::En), "nope");
}

#[test]
fn node_at_span_finds_innermost() {
    let src = "var a = 1\ndef f(x):\n    a = x\nscreen.text(a + 12, 0, 0)\n";
    let p = parse(src);
    let stmt = &p.threads[0].body[0];
    let StmtKind::Screen(ScreenCmd::Text { value, .. }) = &stmt.kind else { panic!() };
    let ExprKind::Binary { rhs, .. } = &value.kind else { panic!() };
    // the literal 12
    assert_eq!(node_at_span(&p, rhs.span), Some(rhs.id));
    let inner = Span { start: rhs.span.start + 1, end: rhs.span.start + 1, line: rhs.span.line, col: rhs.span.col + 1 };
    assert_eq!(node_at_span(&p, inner), Some(rhs.id));
    // the `+` sits between operands: the binary expression
    let plus = src.find('+').unwrap() as u32;
    assert_eq!(node_at_span(&p, Span { start: plus, end: plus + 1, line: 4, col: 15 }), Some(value.id));
    // `screen` -> the statement
    assert_eq!(node_at_span(&p, Span { start: stmt.span.start, end: stmt.span.start + 3, line: 4, col: 1 }), Some(stmt.id));
    // the declaration and the statement inside the def
    assert_eq!(node_at_span(&p, Span { start: 4, end: 5, line: 1, col: 5 }), Some(p.vars[0].id));
    let inner_set = &p.functions[0].body[0];
    assert_eq!(node_at_span(&p, inner_set.span), Some(inner_set.id));
    // checker diagnostics land on a node
    let p2 = parse("var a = 1\nb = a\nwait until 3\n");
    for d in check(&p2) {
        assert!(node_at_span(&p2, d.span).is_some(), "{d:?}");
    }
    assert_eq!(node_at_span(&p, Span::default()), None);
}

#[test]
fn ports_are_inferred() {
    let p = parse(&example("motor_touch"));
    let ports = infer_ports(&p);
    assert_eq!(ports.sensors, [SensorDevice::Touch, SensorDevice::None, SensorDevice::None, SensorDevice::None]);
    assert_eq!(ports.motors, [MotorDevice::None, MotorDevice::Large, MotorDevice::None, MotorDevice::None]);
    let p = parse(
        "def f():\n    medium.A.on(10)\nthread:\n    wait until ultrasonic(4).cm < 5\nx = motor.D.degrees\ngyro(2).reset()\n\
         tank.BC.on(1, 1)\nmotor.C.on(5)\nmedium.D.on(3)\nwait until color(3).color == 1 or infrared(4).proximity > 3\n",
    );
    let ports = infer_ports(&p);
    assert_eq!(ports.motors, [MotorDevice::Medium, MotorDevice::Large, MotorDevice::Large, MotorDevice::Medium]);
    assert_eq!(
        ports.sensors,
        [SensorDevice::None, SensorDevice::Gyro, SensorDevice::Color, SensorDevice::Ultrasonic]
    );
    let only_read = parse("x = motor.A.speed\n");
    assert_eq!(infer_ports(&only_read).motors[0], MotorDevice::Large);
    assert_eq!(infer_ports(&parse("")), Ports::default());
}

// ------------------------------------------------------------------ catalog

fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Object(m) => m.values().for_each(|x| strings(x, out)),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        _ => {}
    }
}

fn bky_refs(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = s;
    while let Some(i) = rest.find("%{BKY_") {
        let r = &rest[i + 6..];
        let j = r.find('}').expect("closing brace");
        out.push(r[..j].to_string());
        rest = &r[j..];
    }
    out
}

#[test]
fn catalog_is_complete() {
    let c = catalog();
    let defined: HashSet<String> =
        c["blocks"].as_array().unwrap().iter().map(|b| b["type"].as_str().unwrap().to_string()).collect();
    assert_eq!(defined.len(), SPECS.len());
    // every block type program_to_blocks produces is defined
    let mut used = block_types(&program_to_blocks(&every_construct(), None).workspace);
    for e in EXAMPLES {
        used.extend(block_types(&program_to_blocks(&parse(&example(e)), None).workspace));
    }
    for t in &used {
        assert!(defined.contains(t), "{t} used but not defined");
    }
    // toolbox and template entries are defined
    let mut tb = BTreeSet::new();
    for cat in c["categories"].as_array().unwrap() {
        tb.extend(block_types(&cat["contents"]));
        assert!(!cat["name"]["zh-Hant"].as_str().unwrap().is_empty());
        assert!(!cat["name"]["en"].as_str().unwrap().is_empty());
        assert!(cat["colour"].as_str().unwrap().starts_with('#'));
        assert!(c["styles"].get(cat["style"].as_str().unwrap()).is_some());
    }
    tb.extend(block_types(&c["templates"]));
    for t in &tb {
        assert!(defined.contains(t), "toolbox {t} not defined");
    }
    let cats: Vec<&str> = c["categories"].as_array().unwrap().iter().map(|c| c["name"]["zh-Hant"].as_str().unwrap()).collect();
    assert_eq!(cats, ["大型馬達", "中型馬達", "雙馬達", "觸碰", "顏色", "超音波", "陀螺儀", "紅外線", "主機", "控制", "運算", "變數", "螢幕", "聲音", "我的積木"]);
    // every block style exists
    for b in c["blocks"].as_array().unwrap() {
        assert!(c["styles"].get(b["style"].as_str().unwrap()).is_some(), "{b}");
    }
    // every message reference exists in both languages
    let mut all = vec![];
    strings(&c["blocks"], &mut all);
    strings(&c["categories"], &mut all);
    for s in &all {
        for k in bky_refs(s) {
            for lang in ["zh-Hant", "en"] {
                let m = c["messages"][lang][&k].as_str().unwrap_or("");
                assert!(!m.is_empty(), "missing {lang} message {k}");
            }
        }
    }
    // the BlockDiag keys this crate emits
    for k in [
        "blocks.empty_input", "blocks.loose", "blocks.misplaced", "blocks.bad_name", "blocks.empty_name",
        "blocks.bad_number", "blocks.bad_list", "blocks.bad_params", "blocks.bad_field", "blocks.comment_ignored",
        "blocks.unknown_block",
    ] {
        assert!(MESSAGES.iter().any(|m| m.0 == k), "{k}");
    }
    // ports metadata
    assert_eq!(c["ports"]["ev3_touch"][0]["device"], "touch");
    assert_eq!(c["ports"]["ev3_motor_on"][0]["kindField"], "KIND");
    assert_eq!(c["ports"]["ev3_tank_on"].as_array().unwrap().len(), 2);
}

#[test]
fn messages_are_well_formed() {
    let mut keys = HashSet::new();
    for (k, zh, en) in MESSAGES {
        assert!(keys.insert(*k), "duplicate message {k}");
        assert!(!zh.is_empty() && !en.is_empty(), "{k}");
        for m in [zh, en] {
            // Blockly reads `%` + digit as an argument; any other `%` must be followed by a space
            let cs: Vec<char> = m.chars().collect();
            for (i, c) in cs.iter().enumerate() {
                if *c == '%' {
                    let nx = cs.get(i + 1).copied().unwrap_or(' ');
                    assert!(nx.is_ascii_digit() || nx == ' ', "{k}: bad % in {m}");
                }
            }
            assert!(!m.contains('\n'), "{k}");
        }
    }
    // each block line uses each of its arguments exactly once, in both languages
    for s in SPECS {
        for (msg, args) in s.lines {
            if msg.starts_with('%') {
                continue;
            }
            let (_, zh, en) = MESSAGES.iter().find(|m| m.0 == *msg).unwrap_or_else(|| panic!("no message {msg}"));
            for m in [zh, en] {
                let mut found = vec![];
                let cs: Vec<char> = m.chars().collect();
                let mut i = 0;
                while i < cs.len() {
                    if cs[i] == '%' && cs.get(i + 1).is_some_and(|c| c.is_ascii_digit()) {
                        let mut j = i + 1;
                        let mut n = 0;
                        while j < cs.len() && cs[j].is_ascii_digit() {
                            n = n * 10 + cs[j].to_digit(10).unwrap() as usize;
                            j += 1;
                        }
                        found.push(n);
                        i = j;
                    } else {
                        i += 1;
                    }
                }
                found.sort();
                let want: Vec<usize> = (1..=args.len()).collect();
                assert_eq!(found, want, "{} {msg}: {m}", s.ty);
            }
        }
        assert!(MESSAGES.iter().any(|m| m.0 == s.tooltip_key()), "tooltip {}", s.tooltip_key());
        for a in s.args() {
            if let Arg::Drop(_, o) | Arg::DropAny(_, o) = a {
                for (_, label) in o.iter() {
                    if label.starts_with("EV3_") {
                        assert!(MESSAGES.iter().any(|m| m.0 == *label), "{label}");
                    }
                }
            }
        }
    }
}

/// Writes JSON fixtures for the frontend tests (`app/tests/fixtures/`), so the TypeScript side
/// can be tested without building the WASM core. Run with `EV3_WRITE_FIXTURES=1`.
#[test]
fn write_fixtures() {
    if std::env::var("EV3_WRITE_FIXTURES").is_err() {
        return;
    }
    let dir = format!("{}/../../app/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/blocks-catalog.json"), serde_json::to_string_pretty(&catalog()).unwrap()).unwrap();
    for name in EXAMPLES {
        let doc = program_to_blocks(&parse(&example(name)), None);
        std::fs::write(format!("{dir}/blocks-{name}.json"), serde_json::to_string(&doc).unwrap()).unwrap();
    }
    let doc = program_to_blocks(&every_construct(), None);
    std::fs::write(format!("{dir}/blocks-every.json"), serde_json::to_string(&doc).unwrap()).unwrap();
}

/// Every string the block catalog sends to the GUI (labels, tooltips, drop-down texts, category
/// names) is plain text: icons belong to the GUI components, not to the message tables.
#[test]
fn catalog_strings_have_no_emoji() {
    fn walk(v: &Value, path: &str, bad: &mut Vec<String>) {
        match v {
            Value::String(s) => {
                if let Some(c) = ev3_ir::i18n::find_emoji(s) {
                    bad.push(format!("{path}: {c:?} in {s:?}"));
                }
            }
            Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| walk(x, &format!("{path}[{i}]"), bad)),
            Value::Object(o) => o.iter().for_each(|(k, x)| walk(x, &format!("{path}.{k}"), bad)),
            _ => {}
        }
    }
    let mut bad = Vec::new();
    for (k, zh, en) in MESSAGES {
        for s in [zh, en] {
            if let Some(c) = ev3_ir::i18n::find_emoji(s) {
                bad.push(format!("MESSAGES {k}: {c:?} in {s:?}"));
            }
        }
    }
    walk(&catalog::catalog(), "catalog", &mut bad);
    assert!(bad.is_empty(), "emoji in UI strings:\n{}", bad.join("\n"));
}
