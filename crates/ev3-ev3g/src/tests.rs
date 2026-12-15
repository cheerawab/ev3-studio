//! Crate tests: real EV3-G files validate and import, exported programs validate, round trips.

use crate::equation::fmt_num;
use crate::export::{inline_calls, negate};
use crate::*;
use ev3_ir::*;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn reference() -> Option<PathBuf> {
    let r = repo().join("reference");
    r.join("samples-mindpile").is_dir().then_some(r)
}

fn find_files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            find_files(&p, ext, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some(ext) {
            out.push(p);
        }
    }
}

fn parse(src: &str) -> Program {
    ev3_lang::parse(src).unwrap_or_else(|d| {
        panic!(
            "{:?}",
            d.iter().map(|x| x.render(Lang::En)).collect::<Vec<_>>()
        )
    })
}

/// EV3-G's reading of a `Name` in Project.lvprojx (`QualifiedName.Parse`): which character it
/// would refuse, if any.
fn refused_in_name(name: &str) -> Option<char> {
    let mut first = true;
    let mut it = name.chars();
    while let Some(c) = it.next() {
        if c == ':' {
            first = true;
            continue;
        }
        let plain = |c: char| c == '_' || if first { c.is_alphabetic() } else { c.is_alphanumeric() };
        if c == '\\' {
            // only what cannot stand by itself may be escaped
            match it.next() {
                Some(n) if n == ':' || n == '\\' || !plain(n) => {}
                other => return Some(other.unwrap_or('\\')),
            }
        } else if !plain(c) {
            return Some(c);
        }
        first = false;
    }
    None
}

/// A program whose name begins with a digit (a file `16.ev3s`): EV3-G 1.4.5 ended with
/// "The character '1' should be escaped with '\'. in '16\.ev3p'" on such a project.
#[test]
fn names_in_the_project_file_are_ones_ev3g_reads() {
    assert_eq!(refused_in_name("16\\.ev3p"), Some('1'), "the name that crashed EV3-G");
    assert_eq!(refused_in_name("vi\\.lib_PBR"), None);
    for name in ["16", "2nd try", "_x", "Program", "釣魚 3", "a-b (1)"] {
        let mut p = parse("wait 1\n");
        p.name = name.to_string();
        let e = export(&p);
        let mut seen = 0;
        for part in e.project_xml.split(" Name=\"").skip(1) {
            let n = &part[..part.find('"').unwrap()];
            if part.contains("Reference") || n.ends_with("ev3p") {
                assert_eq!(refused_in_name(n), None, "{name:?}: Name=\"{n}\"");
                seen += 1;
            }
        }
        assert!(seen >= 5, "{name:?}: {seen} names checked");
    }
    let mut p = parse("wait 1\n");
    p.name = "16".into();
    assert!(export(&p).project_xml.contains(r#"Name="\16\.ev3p""#));
}

fn export(p: &Program) -> Export {
    let e = export_ev3(p, &ExportOptions::default()).unwrap_or_else(|e| panic!("{e}"));
    let r = validate_ev3p(&e.program_xml);
    assert!(r.is_clean(), "program: {:#?}", r);
    let r = validate_ev3(&e.bytes);
    assert!(r.is_clean(), "project: {:#?}", r);
    e
}

// ---------------------------------------------------------------- normalisation for round trips
fn rule(s: Expr) -> StmtKind {
    match s.kind {
        ExprKind::Unary { op: UnOp::Not, arg } => StmtKind::While {
            cond: *arg,
            body: vec![],
        },
        k => StmtKind::RepeatUntil {
            cond: Expr::new(k),
            body: vec![],
        },
    }
}

fn norm_body(body: &[Stmt], scope: &ev3_ir::Scope) -> Vec<Stmt> {
    let mut out = vec![];
    for s in body {
        let mut s = s.clone();
        let is_while = matches!(s.kind, StmtKind::While { .. });
        match &mut s.kind {
            StmtKind::Comment(_) | StmtKind::Screen(ScreenCmd::Update) => continue,
            StmtKind::If {
                then_body,
                else_body,
                ..
            } => {
                *then_body = norm_body(then_body, scope);
                *else_body = norm_body(else_body, scope);
            }
            StmtKind::Repeat { body, .. } => *body = norm_body(body, scope),
            StmtKind::Forever { body } => {
                *body = norm_body(body, scope);
                if body.len() == 1 {
                    if let StmtKind::If {
                        cond,
                        then_body,
                        else_body,
                    } = &body[0].kind
                    {
                        if else_body.is_empty()
                            && then_body.len() == 1
                            && matches!(then_body[0].kind, StmtKind::Break)
                        {
                            s.kind = StmtKind::Wait(Wait::Until(cond.clone()));
                        }
                    }
                }
            }
            StmtKind::While { cond, body } | StmtKind::RepeatUntil { cond, body } => {
                let b = norm_body(body, scope);
                let stop = if is_while {
                    negate(cond, scope)
                } else {
                    cond.clone()
                };
                let mut k = rule(stop);
                match &mut k {
                    StmtKind::While { body, .. } | StmtKind::RepeatUntil { body, .. } => *body = b,
                    _ => {}
                }
                s.kind = k;
            }
            StmtKind::Screen(ScreenCmd::Text { value, .. }) => {
                if let ExprKind::Number(v) = value.kind {
                    *value = Expr::new(ExprKind::Text(fmt_num(v)));
                }
            }
            _ => {}
        }
        let stop = matches!(s.kind, StmtKind::Stop);
        out.push(s);
        if stop {
            break;
        }
    }
    out
}

fn norm(p: &Program) -> Program {
    let mut w = vec![];
    let mut q = inline_calls(p, &mut w);
    q.name = "P".into();
    q.trailing_comments.clear();
    for v in &mut q.vars {
        v.comments.clear();
    }
    for t in &mut q.threads {
        t.comments.clear();
    }
    let types: std::collections::HashMap<String, Type> =
        q.vars.iter().map(|v| (v.name.clone(), v.ty())).collect();
    let scope = ev3_ir::Scope {
        globals: types.iter().map(|(k, v)| (k.as_str(), *v)).collect(),
        params: Default::default(),
    };
    for t in &mut q.threads {
        t.body = norm_body(&t.body, &scope);
    }
    // leading constant sets of the first thread = initial values
    let mut hoisted = std::collections::HashSet::new();
    let body = std::mem::take(&mut q.threads[0].body);
    let mut rest = vec![];
    let mut leading = true;
    for s in body {
        if leading {
            if let StmtKind::Set { var, value } = &s.kind {
                let lit = match (&value.kind, types.get(var)) {
                    (ExprKind::Number(v), Some(Type::Number)) => Some(Literal::Number(*v)),
                    (ExprKind::Bool(v), Some(Type::Bool)) => Some(Literal::Bool(*v)),
                    (ExprKind::Text(v), Some(Type::Text)) => Some(Literal::Text(v.clone())),
                    _ => None,
                };
                if let Some(lit) = lit {
                    if hoisted.insert(var.clone()) {
                        if let Some(d) = q.vars.iter_mut().find(|d| d.name == *var) {
                            d.init = lit;
                        }
                        continue;
                    }
                }
            }
            leading = false;
        }
        rest.push(s);
    }
    q.threads[0].body = rest;
    q.normalized()
}

fn round_trip(src: &str) {
    let p = parse(src);
    assert!(
        check(&p).iter().all(|d| !d.is_error()),
        "{:?}",
        check(&p)
            .iter()
            .map(|d| d.render(Lang::En))
            .collect::<Vec<_>>()
    );
    let e = export(&p);
    let imp = import_ev3(&e.bytes).unwrap();
    let a = norm(&p);
    let b = norm(&imp.program);
    if a != b {
        let pa = ev3_lang::print(&a);
        let pb = ev3_lang::print(&b);
        for (i, (x, y)) in pa.lines().zip(pb.lines()).enumerate() {
            assert_eq!(x, y, "line {} (left = original, right = imported)\n--- original\n{pa}\n--- imported\n{pb}\nwarnings: {:?}", i + 1, imp.warnings);
        }
        assert_eq!(pa, pb, "warnings: {:?}", imp.warnings);
        assert_eq!(a, b);
    }
}

// ---------------------------------------------------------------- real EV3-G files
#[test]
fn real_samples_validate_and_import() {
    let Some(r) = reference() else { return };
    let mut files = vec![];
    find_files(&r.join("samples-mindpile"), "ev3p", &mut files);
    assert!(files.len() >= 10, "{files:?}");
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        let rep = validate_ev3p(&text);
        let human = f.to_string_lossy().contains("human readable");
        if !human {
            assert!(rep.is_ok(), "{}: {:#?}", f.display(), rep.problems);
            assert!(rep.blocks > 0);
        }
        let imp = import_ev3p(&text, &[]);
        assert!(imp.is_ok(), "{}: {:?}", f.display(), imp.err());
    }
}

#[test]
fn template_projects_validate_and_import() {
    let Some(r) = reference() else { return };
    for name in ["EV3Dino", "EV3Fishing3", "EV3Tetris"] {
        let bytes = std::fs::read(r.join("ev3-template").join(format!("{name}.ev3"))).unwrap();
        let rep = validate_ev3(&bytes);
        assert!(rep.is_ok(), "{name}: {:#?}", rep.problems);
        // the old generator still wrote Activity files
        assert!(
            rep.warnings.iter().any(|w| w.contains("Activity")),
            "{name}"
        );
        let imp = import_ev3(&bytes).unwrap();
        assert!(imp.program.stmt_count() > 10, "{name}");
        let errs: Vec<&String> = imp
            .warnings
            .iter()
            .filter(|w| w.starts_with("ev3g.check"))
            .collect();
        assert!(errs.is_empty(), "{name}: {errs:?}");
        // re-export of the imported program is valid too
        let e = export_ev3(&imp.program, &ExportOptions::default())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let rep = validate_ev3(&e.bytes);
        assert!(rep.is_clean(), "{name}: {:#?}", rep);
    }
    let tpl = std::fs::read_to_string(r.join("ev3-template/Program.ev3p")).unwrap();
    assert!(validate_ev3p(&tpl).is_clean(), "{:#?}", validate_ev3p(&tpl));
}

#[test]
fn imported_samples_reexport() {
    let Some(r) = reference() else { return };
    let mut files = vec![];
    find_files(&r.join("samples-mindpile"), "ev3p", &mut files);
    for f in files
        .iter()
        .filter(|f| !f.to_string_lossy().contains("human readable"))
    {
        let text = std::fs::read_to_string(f).unwrap();
        let imp = import_ev3p(&text, &[]).unwrap();
        let e = export_ev3(&imp.program, &ExportOptions::default())
            .unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let rep = validate_ev3(&e.bytes);
        assert!(rep.is_ok(), "{}: {:#?}", f.display(), rep.problems);
    }
}

#[test]
fn imports_real_constructs() {
    let Some(r) = reference() else { return };
    // the advancedmath sample's result is not wired anywhere: nothing to execute
    let text =
        std::fs::read_to_string(r.join("samples-mindpile/advancedmath/Program.ev3p")).unwrap();
    assert!(import_ev3p(&text, &[]).unwrap().program.threads[0]
        .body
        .is_empty());
    let text = std::fs::read_to_string(r.join("samples-mindpile/switch/Program.ev3p")).unwrap();
    let printed = ev3_lang::print(&import_ev3p(&text, &[]).unwrap().program);
    assert!(printed.contains("if touch(1).pressed:"), "{printed}");
    let text =
        std::fs::read_to_string(r.join("samples-mindpile/switchnumeric/Program.ev3p")).unwrap();
    let printed = ev3_lang::print(&import_ev3p(&text, &[]).unwrap().program);
    assert!(printed.contains("color(3).color"), "{printed}");
    let bytes = std::fs::read(r.join("ev3-template/EV3Fishing3.ev3")).unwrap();
    let imp = import_ev3(&bytes).unwrap();
    let printed = ev3_lang::print(&imp.program);
    assert!(
        printed.contains("forever:")
            && printed.contains("motor.B.raw(")
            && printed.contains("floor("),
        "{printed}"
    );
    // its wait-for-bumped loops (ButtonCompare Action 2) have no IR equivalent and stay EV3-G blocks
    let unsupported: Vec<&String> = imp
        .warnings
        .iter()
        .filter(|w| w.contains("unsupported"))
        .collect();
    assert!(unsupported.len() <= 1, "{:?}", imp.warnings);
}

// ---------------------------------------------------------------- export
#[test]
fn examples_export_and_validate() {
    let mut files = vec![];
    find_files(&repo().join("examples"), "ev3s", &mut files);
    assert!(files.len() >= 4, "{files:?}");
    for f in files {
        let src = std::fs::read_to_string(&f).unwrap();
        let p = parse(&src);
        let e = export(&p);
        let imp = import_ev3(&e.bytes).unwrap();
        assert!(
            imp.warnings.is_empty(),
            "{}: {:?}",
            f.display(),
            imp.warnings
        );
        let (a, b) = (norm(&p), norm(&imp.program));
        if a != b {
            let (pa, pb) = (ev3_lang::print(&a), ev3_lang::print(&b));
            for (i, (x, y)) in pa.lines().zip(pb.lines()).enumerate() {
                assert_eq!(x, y, "{} line {}", f.display(), i + 1);
            }
            assert_eq!(pa, pb);
        }
    }
}

#[test]
fn fishing_sized_program_fits_the_budget() {
    let e = export(&parse(FISH90));
    let budget = ExportOptions::default();
    assert!(
        (80..=budget.max_blocks).contains(&e.block_count),
        "{} blocks",
        e.block_count
    );
    assert!(
        e.program_xml.len() < budget.max_program_bytes,
        "{} bytes",
        e.program_xml.len()
    );
    assert!(
        e.warnings.iter().all(|w| !w.starts_with("ev3g.size")),
        "{:?}",
        e.warnings
    );
    round_trip(FISH90);
    // the examples/fishing.ev3s port is bigger than the budget: it exports, with a warning
    let src = std::fs::read_to_string(repo().join("examples/fishing.ev3s")).unwrap();
    let e = export(&parse(&src));
    assert!(
        e.warnings.iter().any(|w| w.starts_with("ev3g.size")),
        "{} blocks {:?}",
        e.block_count,
        e.warnings
    );
}

/// Fishing duel written compactly (dataflow style like the owner's EV3Fishing3, ~90 blocks).
const FISH90: &str = r#"var fx = -12
var fy = 60
var fv = 1
var fs = 0
var sc1 = 0
var sc2 = 0
var d1 = 0
var d2 = 0
var tl = 90
var n = 0
forever:
    screen.text("FISH DUEL", 17, 20, font=2)
    wait until button.center
    motor.B.reset()
    sc1 = 0
    sc2 = 0
    n = 0
    tl = 90
    screen.clear()
    timer(1).reset()
    repeat until tl < 0.5:
        n = n + 1
        d1 = min(max(motor.B.degrees / 3, 0), 100)
        d2 = min(max(motor.C.degrees / 3, 0), 100)
        screen.rect(fx, fy, 10, 4, fill=True, invert=True)
        if fs == 0:
            fx = fx + fv
            if touch(1).pressed and abs(fx - 39) + abs(fy - 22 - d1) < 8:
                fs = 1
            if touch(2).pressed and abs(fx - 129) + abs(fy - 22 - d2) < 8:
                fs = 2
            if abs(fx - 83) > 97:
                fv = -fv
        else:
            fx = 39 + 90 * (fs - 1)
            fy = 22 + d1 + (d2 - d1) * (fs - 1)
            motor.B.raw(15 * (2 - fs))
            if fy < 27:
                sc1 = sc1 + 2 - fs
                fs = 0
                sound.tone(1200, 0.1, wait=False)
        screen.line(44, 12, 44, 22 + d1)
        screen.rect(fx, fy, 10, 4, fill=True)
        screen.text(sc1, 0, 0)
        tl = 90 - timer(1)
        wait 0.04
    motor.B.coast()
    motor.C.coast()
    screen.text(floor(n / 90 + 0.5), 90, 95)
"#;

#[test]
fn zip_layout_and_framing() {
    let p = parse("var x = 1\nscreen.text(x, 0, 0)\n");
    let e = export(&p);
    let files = crate::project::read_zip(&e.bytes).unwrap();
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "___CopyrightYear",
            "___ProjectTitle",
            "Program.ev3p",
            "Project.lvprojx"
        ]
    );
    assert!(!e.project_xml.contains("Activity"));
    for (n, d) in &files {
        if n.ends_with(".ev3p") || n.ends_with(".lvprojx") {
            assert!(d.starts_with(&[0xEF, 0xBB, 0xBF]), "{n} BOM");
            let t = String::from_utf8(d.clone()).unwrap();
            assert!(
                t.contains("\r\n") && !t.replace("\r\n", "").contains('\n'),
                "{n} CRLF"
            );
        }
    }
    assert!(e
        .project_xml
        .contains(r#"<Datum Name="x" Kind="Variable" Type="X3Numeric" />"#));
}

#[test]
fn variables_with_names_ev3g_does_not_allow_are_renamed() {
    // EV3-G's own dialog only takes 0-9 a-z A-Z space _ - ; `v1` is already in use here
    let p = parse("var 分數 = 3\nvar v1 = 1\nvar 清單 = [1, 2]\nvar ok_name = 0\n分數 = 分數 + v1 + 清單[0] + len(清單)\n清單.append(分數)\n清單[1] = ok_name\nscreen.text(分數, 0, 0)\n");
    let e = export(&p);
    let w: Vec<&String> = e.warnings.iter().filter(|w| w.starts_with("ev3g.var_names")).collect();
    assert_eq!(w.len(), 1, "{:?}", e.warnings);
    assert!(w[0].contains("分數 -> v2") && w[0].contains("清單 -> v3"), "{}", w[0]);
    for name in ["v1", "v2", "ok_name"] {
        assert!(e.project_xml.contains(&format!(r#"<Datum Name="{name}" Kind="Variable" Type="X3Numeric" />"#)), "{name}");
    }
    assert!(e.project_xml.contains(r#"<Datum Name="v3" Kind="Variable" Type="X3NumericArray" />"#));
    // nothing outside ASCII is left in either file
    assert!(e.project_xml.is_ascii() || e.project_xml.trim_start_matches('\u{feff}').is_ascii(), "project");
    assert!(e.program_xml.trim_start_matches('\u{feff}').is_ascii(), "program");
    // the program still means the same: it comes back with the new names
    let back = import_ev3(&e.bytes).unwrap();
    let names: Vec<&str> = back.program.vars.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["v2", "v1", "v3", "ok_name"]);
    // plain names are left alone
    assert!(export(&parse("var a_1 = 0\na_1 = 2\n")).warnings.iter().all(|w| !w.starts_with("ev3g.var_names")));
}

#[test]
fn math_uses_at_most_four_inputs_and_fans_out() {
    let p = parse(
        "var a = 1\nvar b = 2\nvar c = 3\nvar d = 4\nvar e = 5\nvar r = 0\nr = a * b + c * d + e * a - b\nr = r + a\nscreen.text(a + a, 0, 0)\n",
    );
    let e = export(&p);
    let doc = roxmltree::Document::parse(crate::xmlw::strip_bom(&e.program_xml)).unwrap();
    for n in doc
        .descendants()
        .filter(|n| n.attribute("Target") == Some(crate::recipes::MATH))
    {
        let wired = n
            .descendants()
            .filter(|t| t.has_tag_name("Terminal") && t.attribute("Wire").is_some())
            .count();
        assert!(wired <= 4 + 3, "{wired}");
    }
    assert!(e.program_xml.contains("B(0)"), "fan-out expected");
    round_trip("var a = 1\nvar b = 2\nvar c = 3\nvar d = 4\nvar e = 5\nvar r = 0\nr = a * b + c * d + e * a - b\n");
}

#[test]
fn rejects_unexportable() {
    let p = parse("var t = \"a\"\nvar ok = False\nok = t == \"b\"\n");
    assert!(matches!(
        export_ev3(&p, &ExportOptions::default()),
        Err(ExportError::Unsupported(_))
    ));
    let p = parse("wait until button.back\n");
    let r = export_ev3(
        &p,
        &ExportOptions {
            sensor_compare_modes: false,
            ..Default::default()
        },
    );
    assert!(matches!(r, Err(ExportError::Unsupported(_))), "{r:?}");
    let p = parse("x = 1\n");
    assert!(matches!(
        export_ev3(&p, &ExportOptions::default()),
        Err(ExportError::Invalid(_))
    ));
}

// ---------------------------------------------------------------- round trips
#[test]
fn round_trip_expressions() {
    round_trip(
        r#"var x = 0
var y = 2.5
var ok = False
var name = ""
var xs = [1, 2, 3]
x = y * 2 + 1
x = (x + y) * (x - y) / 3 % 7
x = x ** 2 + 2 ** 3 ** 2
x = -x + -(3) + -2
x = abs(x) + sqrt(4) - floor(1.5) + ceil(0.5) + round(2.5)
x = sin(30) + cos(30) + tan(30) + asin(0.5) + acos(0.5) + atan(1) + ln(2) + log(10)
x = min(x, y) + max(x, 3)
x = x + y + xs[0] + xs[1] + len(xs) + motor.B.degrees
x = random(1, 6) + random(x, 10)
ok = x < 3 and y >= 2 or not ok
ok = x == y or x != y or x > y or x <= y
ok = ok == (x < 1)
ok = ok != True
name = "Score: " + x
name = name + "!" + "?" + name
xs[1] = xs[0] + len(xs)
xs.append(x)
x = xs[2]
screen.text(name, 0, 0)
screen.text(ok, 0, 10)
screen.text(x * 2, 0, 20)
"#,
    );
}

#[test]
fn round_trip_sensors() {
    round_trip(
        r#"var v = 0
var b = False
v = color(3).color + color(3).reflected + color(3).ambient
v = ultrasonic(4).cm + ultrasonic(4).inches + gyro(2).angle + gyro(2).rate
v = infrared(4).proximity + motor.B.degrees + motor.C.rotations + motor.A.speed
v = button.id + timer(2)
b = touch(1).pressed or button.center
b = button.left and button.right or button.up and button.down or button.any
"#,
    );
}

#[test]
fn round_trip_control_flow() {
    round_trip(
        r#"var i = 0
var n = 3
var go = True
if go:
    i = 1
elif i == 2:
    i = 3
elif i > 4:
    i = 5
else:
    i = 6
if touch(1).pressed:
    sound.tone(440, 0.1)
if ultrasonic(4).cm < 20:
    i = 0
else:
    i = 1
repeat 3:
    i = i + 1
repeat n:
    wait 0.1
forever:
    i = i + 1
    if i > 10:
        break
    wait 0.01
    if touch(1).pressed:
        break
forever:
    i = i - 1
    if i < 0:
        break
forever:
    wait 0.1
    if not touch(2).pressed:
        break
while i < 5:
    i = i + 1
while go and i < 9:
    i = i + 2
    go = i < 7
repeat until timer(1) > 5:
    wait 0.01
repeat until button.center:
    i = i + 1
wait 0.5
wait i / 10
wait until touch(1).pressed
wait until not button.center
wait until ultrasonic(4).cm < 20
wait until ultrasonic(4).inches >= 3
wait until color(3).color == 5
wait until color(3).reflected > 40
wait until color(3).ambient <= 10
wait until gyro(2).angle != 90
wait until gyro(2).rate == 0
wait until infrared(4).proximity < 30
wait until timer(1) > 2
wait until motor.B.degrees > 360
wait until motor.B.rotations < 2
wait until motor.C.speed >= 10
wait until touch(1).pressed and i > 3
forever:
    i = i + 1
"#,
    );
}

#[test]
fn round_trip_actions() {
    round_trip(
        r#"var p = 40
screen.clear()
screen.text("Hi", 0, 0, font=2)
screen.text(p, 8, 10, font=1, invert=True)
screen.line(0, 22, 177, 22)
screen.line(p, 0, p, 100, invert=True)
screen.rect(p, 10, 20, 30, fill=True)
screen.rect(1, 2, 3, 4, invert=True)
screen.circle(50, 50, 10, fill=True, invert=True)
screen.circle(50, 50, p)
screen.pixel(1, 2)
screen.pixel(p, 3, invert=True)
screen.clear()
screen.update()
timer(1).reset()
gyro(2).reset()
motor.B.on(50)
motor.B.raw(-30)
motor.B.on_for_degrees(50, 360)
motor.C.on_for_rotations(-50, 2.5, brake=False)
motor.B.on_for_seconds(p, 1)
medium.A.on_for_seconds(75, 1)
medium.A.on(p)
medium.A.on_for_degrees(10, 90)
medium.A.on_for_rotations(10, 1)
medium.A.off()
medium.A.coast()
medium.A.reset()
motor.B.off()
motor.C.coast()
motor.B.reset()
tank.BC.on(50, 40)
tank.BC.on_for_degrees(50, 50, 720)
tank.BC.on_for_rotations(p, 50, 2)
tank.BC.on_for_seconds(50, 50, 1, brake=False)
steer.BC.on(0, 60)
steer.BC.on_for_degrees(10, 50, 360)
steer.BC.on_for_rotations(-10, 50, 1)
steer.BC.on_for_seconds(-30, 50, 2)
tank.BC.off()
steer.BC.coast()
sound.tone(440, 0.1, wait=False)
sound.tone(880, 0.2, volume=50)
sound.tone(p * 10, p / 100, volume=p)
sound.stop()
light.green()
light.orange(pulse=True)
light.red()
light.off()
stop
"#,
    );
}

#[test]
fn round_trip_threads_and_blocks() {
    round_trip(
        r#"var score = 0

def beep(hz, label: text):
    sound.tone(hz, 0.1)
    screen.text(label, 0, 0)

thread:
    forever:
        light.green(pulse=True)
        wait 0.5
        light.off()
        wait 0.5

thread:
    wait until touch(2).pressed
    score = score + 10

beep(440, "a")
beep(score, "b")
score = score + 1
"#,
    );
}

#[test]
fn round_trip_of_unsupported_block() {
    let Some(r) = reference() else { return };
    let text = std::fs::read_to_string(r.join("samples-mindpile/actions/Program.ev3p")).unwrap();
    let imp = import_ev3p(&text, &[]).unwrap();
    let count = |p: &Program| {
        let mut n = 0;
        for t in &p.threads {
            visit::walk_stmts(&t.body, &mut |s| {
                if matches!(s.kind, StmtKind::Unsupported { .. }) {
                    n += 1
                }
            });
        }
        n
    };
    let n1 = count(&imp.program);
    assert!(n1 > 0);
    let e = export(&imp.program);
    let again = import_ev3(&e.bytes).unwrap();
    assert_eq!(count(&again.program), n1);
}

// ---------------------------------------------------------------- probes / validator
#[test]
fn probes_are_valid() {
    let dir = repo().join("target/ev3g-probes");
    let paths = probes::write_probe_set(&dir).unwrap();
    assert!(paths.len() >= 40, "{}", paths.len());
    for p in &paths {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            name.starts_with("probe_") && name.ends_with(".ev3"),
            "{name}"
        );
        let bytes = std::fs::read(p).unwrap();
        let rep = validate_ev3(&bytes);
        assert!(rep.is_clean(), "{name}: {rep:#?}");
        let imp = import_ev3(&bytes).unwrap();
        assert!(
            imp.warnings.iter().all(|w| !w.contains("unsupported")),
            "{name}: {:?}",
            imp.warnings
        );
    }
    for (name, p) in probes::probe_programs() {
        let e = export_ev3(&p, &ExportOptions::default()).unwrap();
        assert!(e.block_count < 40, "{name}: {}", e.block_count);
    }
}

#[test]
fn validator_finds_problems() {
    let p = parse("var x = 1\nscreen.text(x, 0, 0)\n");
    let e = export(&p);
    let broken = e.program_xml.replacen("Wire=\"w", "Wire=\"zz", 1);
    assert!(!validate_ev3p(&broken).is_ok());
    let q = parse("var x = 1\nx = x + 1\n");
    let e = export(&q);
    let bad = e
        .program_xml
        .replace("ConfiguredValue=\"a+1\"", "ConfiguredValue=\"a+\"");
    assert_ne!(bad, e.program_xml);
    assert!(!validate_ev3p(&bad).is_ok());
    assert!(!validate_ev3p("<x").is_ok());
    assert!(!validate_ev3(b"not a zip").is_ok());
}

#[test]
fn readme_lists_every_recipe() {
    let readme =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md")).unwrap();
    for r in crate::recipes::RECIPES {
        let name = crate::recipes::unescape(r.target);
        let short = name.trim_start_matches("X3.Lib:");
        let short = short
            .rsplit('_')
            .next()
            .filter(|_| short.contains("MathEquation"))
            .unwrap_or(short);
        assert!(readme.contains(short), "README.md does not mention {name}");
    }
}

#[test]
#[ignore]
fn print_recipe_table() {
    for r in crate::recipes::RECIPES {
        let name = crate::recipes::unescape(r.target);
        let name = name.replace("X3Placeholder_2A058539-ED76-4476-93FE-CCE8AA559C5A_", "…_");
        let use_ = if r.import_only {
            "import"
        } else {
            "export+import"
        };
        println!(
            "| `{}` | {} | {:?} | {} | {} |",
            name,
            r.status.tag(),
            r.kind,
            use_,
            r.note
        );
    }
}

#[test]
fn warns_that_ev3g_cannot_show_chinese() {
    let e = export(&parse("screen.text(\"釣魚 OK\", 0, 0)\nwait 1\n"));
    let w: Vec<&String> = e.warnings.iter().filter(|w| w.starts_with("ev3g.text_glyphs")).collect();
    assert_eq!(w.len(), 1, "{:?}", e.warnings);
    assert!(w[0].contains("2 character(s)") && w[0].contains("釣魚"), "{}", w[0]);
    let e = export(&parse("screen.text(\"fish OK\", 0, 0)\nwait 1\n"));
    assert!(!e.warnings.iter().any(|w| w.starts_with("ev3g.text_glyphs")), "{:?}", e.warnings);
}
