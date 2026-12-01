//! Platform-independent API layer used by the WASM bindings (and testable with `cargo test`).
//! Every function takes/returns plain Rust values; results are serde types serialised to JSON
//! by the bindings. Diagnostics are rendered in the requested language.

use ev3_blocks::{BlocksDoc, Layout, Ports};
use ev3_ir::{Diagnostic, Lang, Program, Severity};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `"zh-Hant"` (default) or `"en"`.
pub fn lang(s: &str) -> Lang {
    if s.eq_ignore_ascii_case("en") {
        Lang::En
    } else {
        Lang::ZhHant
    }
}

/// A diagnostic as the frontend sees it (`Diag` in app/src/lib/types.ts).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Diag {
    pub severity: String,
    pub key: String,
    pub message: String,
    pub line: u32,
    pub col: u32,
    /// UTF-8 byte offsets into the text.
    pub start: u32,
    pub end: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<u32>,
    #[serde(rename = "blockId", skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
}

fn severity(s: Severity) -> String {
    match s {
        Severity::Error => "error".into(),
        Severity::Warning => "warning".into(),
    }
}

/// Converts a core diagnostic; `prog` (parsed from the same text) gives the IR node id.
pub fn diag(d: &Diagnostic, lang: Lang, prog: Option<&Program>) -> Diag {
    let node = if d.span.line > 0 { prog.and_then(|p| ev3_blocks::node_at_span(p, d.span)).map(|b| b.0) } else { None };
    Diag {
        severity: severity(d.severity),
        key: d.key.clone(),
        message: d.message(lang),
        line: d.span.line,
        col: d.span.col,
        start: d.span.start,
        end: d.span.end,
        node,
        block_id: None,
    }
}

fn diags(ds: &[Diagnostic], lang: Lang, prog: Option<&Program>) -> Vec<Diag> {
    ds.iter().map(|d| diag(d, lang, prog)).collect()
}

/// Parses and checks: syntax errors, or (if the syntax is fine) all check diagnostics.
/// Returns the parsed program when there are no syntax errors.
pub fn analyze(text: &str) -> (Option<Program>, Vec<Diagnostic>) {
    let (p, mut d) = ev3_lang::parse_lenient(text);
    if ev3_ir::has_errors(&d) {
        return (None, d);
    }
    d.extend(ev3_ir::check(&p));
    (Some(p), d)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckOut {
    /// No errors (warnings allowed).
    pub ok: bool,
    /// The text parses (there may still be type errors).
    pub parsed: bool,
    pub diagnostics: Vec<Diag>,
}

pub fn check(text: &str, lang: Lang) -> CheckOut {
    let (p, d) = analyze(text);
    CheckOut { ok: !ev3_ir::has_errors(&d), parsed: p.is_some(), diagnostics: diags(&d, lang, p.as_ref()) }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FormatOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub diagnostics: Vec<Diag>,
}

pub fn format(text: &str, lang: Lang) -> FormatOut {
    match ev3_lang::format(text) {
        Ok(t) => FormatOut { text: Some(t), diagnostics: vec![] },
        Err(d) => FormatOut { text: None, diagnostics: diags(&d, lang, None) },
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToBlocksOut {
    /// Absent when the text has syntax errors.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<BlocksDoc>,
    /// IR node id (pre-order in the text) -> Blockly block id in `doc`.
    #[serde(rename = "idMap")]
    pub id_map: BTreeMap<String, String>,
    /// Check diagnostics; `blockId` is set where the node has a block.
    pub diagnostics: Vec<Diag>,
}

pub fn text_to_blocks(text: &str, layout: Option<&Layout>, lang: Lang) -> ToBlocksOut {
    let (p, d) = analyze(text);
    let mut out = diags(&d, lang, p.as_ref());
    let Some(p) = p else {
        return ToBlocksOut { doc: None, id_map: BTreeMap::new(), diagnostics: out };
    };
    let (doc, map) = ev3_blocks::program_to_blocks_mapped(&p, layout);
    let id_map: BTreeMap<u32, String> = map.into_iter().collect();
    for x in &mut out {
        x.block_id = x.node.and_then(|n| id_map.get(&n).cloned());
    }
    ToBlocksOut { doc: Some(doc), id_map: id_map.into_iter().map(|(k, v)| (k.to_string(), v)).collect(), diagnostics: out }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToTextOut {
    /// Canonical text of the block program.
    pub text: String,
    /// IR node id (pre-order in `text`) -> Blockly block id.
    #[serde(rename = "idMap")]
    pub id_map: BTreeMap<String, String>,
    /// Block problems (with `blockId`) + check diagnostics of `text` (with line/col and, where
    /// the node is known, `blockId`).
    pub diagnostics: Vec<Diag>,
    pub layout: Layout,
}

pub fn blocks_to_text(doc: &BlocksDoc, lang: Lang) -> ToTextOut {
    let fb = ev3_blocks::blocks_to_program(doc);
    let text = ev3_lang::print(&fb.program);
    let id_map: BTreeMap<u32, String> = fb.id_map.iter().cloned().collect();
    let mut out: Vec<Diag> = fb
        .diagnostics
        .iter()
        .map(|bd| Diag {
            severity: bd.severity.clone(),
            key: bd.key.clone(),
            message: ev3_blocks::block_diag_message(bd, lang),
            line: 0,
            col: 0,
            start: 0,
            end: 0,
            node: None,
            block_id: Some(bd.block_id.clone()),
        })
        .collect();
    // Check the printed text: its pre-order ids equal the renumbered ids of `fb.program`.
    let (p, d) = analyze(&text);
    for mut x in diags(&d, lang, p.as_ref()) {
        x.block_id = x.node.and_then(|n| id_map.get(&n).cloned());
        out.push(x);
    }
    ToTextOut { text, id_map: id_map.into_iter().map(|(k, v)| (k.to_string(), v)).collect(), diagnostics: out, layout: fb.layout }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CompileOut {
    pub ok: bool,
    pub diagnostics: Vec<Diag>,
    /// Global variables (name, type, offset, size) for watch views.
    pub globals: Vec<ev3_compiler::Symbol>,
}

/// Compiles text to `.rbf` bytes (empty on errors).
pub fn compile(text: &str, lang: Lang) -> (CompileOut, Vec<u8>) {
    let (p, d) = analyze(text);
    let Some(p) = p else {
        return (CompileOut { ok: false, diagnostics: diags(&d, lang, None), globals: vec![] }, vec![]);
    };
    match ev3_compiler::compile(&p, &ev3_compiler::CompileOptions::default()) {
        Ok(c) => (CompileOut { ok: true, diagnostics: diags(&c.warnings, lang, Some(&p)), globals: c.globals }, c.bytes),
        Err(e) => (CompileOut { ok: false, diagnostics: diags(&e, lang, Some(&p)), globals: vec![] }, vec![]),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportOut {
    pub ok: bool,
    pub warnings: Vec<String>,
    pub diagnostics: Vec<Diag>,
    #[serde(rename = "blockCount")]
    pub block_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Exports text as an EV3-G project (`.ev3` zip bytes; empty on errors).
pub fn export_ev3(text: &str, title: &str, lang: Lang) -> (ExportOut, Vec<u8>) {
    let (p, d) = analyze(text);
    let fail = |diagnostics: Vec<Diag>, error: Option<String>| ExportOut { ok: false, warnings: vec![], diagnostics, block_count: 0, error };
    let Some(mut p) = p else {
        return (fail(diags(&d, lang, None), None), vec![]);
    };
    if ev3_ir::has_errors(&d) {
        return (fail(diags(&d, lang, Some(&p)), None), vec![]);
    }
    let title = if title.trim().is_empty() { "Project".to_string() } else { title.trim().to_string() };
    p.name = title.clone();
    let opts = ev3_ev3g::ExportOptions { project_title: title, ..Default::default() };
    match ev3_ev3g::export_ev3(&p, &opts) {
        Ok(e) => (
            ExportOut { ok: true, warnings: e.warnings, diagnostics: diags(&d, lang, Some(&p)), block_count: e.block_count, error: None },
            e.bytes,
        ),
        Err(e) => (fail(diags(&d, lang, Some(&p)), Some(e.to_string())), vec![]),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn import_ev3(bytes: &[u8]) -> ImportOut {
    match ev3_ev3g::import_ev3(bytes) {
        Ok(i) => ImportOut { text: Some(ev3_lang::print(&i.program)), name: Some(i.program.name.clone()), warnings: i.warnings, error: None },
        Err(e) => ImportOut { text: None, name: None, warnings: vec![], error: Some(e.to_string()) },
    }
}

/// Devices the program uses, or `None` when the text does not parse.
pub fn infer_ports(text: &str) -> Option<Ports> {
    ev3_lang::parse(text).ok().map(|p| ev3_blocks::infer_ports(&p))
}

/// Simulator configuration from the frontend (`SimConfig` in the contract).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SimConfig {
    pub motor_types: Vec<String>,
    pub program_name: String,
    pub instructions_per_second: Option<f64>,
}

pub fn vm_config(cfg: &SimConfig, fonts: Option<Vec<Vec<u8>>>) -> ev3_vm::VmConfig {
    let mut c = ev3_vm::VmConfig { program_name: cfg.program_name.clone(), font_bmps: fonts, ..Default::default() };
    for (i, t) in cfg.motor_types.iter().take(4).enumerate() {
        c.motor_types[i] = if t.eq_ignore_ascii_case("medium") { ev3_vm::MotorType::Medium } else { ev3_vm::MotorType::Large };
    }
    if let Some(ips) = cfg.instructions_per_second {
        if ips.is_finite() && ips > 0.0 {
            c.instructions_per_second = ips;
        }
    }
    c
}

/// LCD as 178*128 bytes (row-major, 1 = black).
pub fn lcd_bytes(l: &ev3_vm::Lcd) -> Vec<u8> {
    let (w, h) = (l.width() as i32, l.height() as i32);
    let mut v = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            v.push(l.pixel(x, y) as u8);
        }
    }
    v
}

pub fn sensor_kind(s: &str) -> ev3_vm::SensorKind {
    match s {
        "touch" => ev3_vm::SensorKind::Touch,
        "color" => ev3_vm::SensorKind::Color,
        "ultrasonic" => ev3_vm::SensorKind::Ultrasonic,
        "gyro" => ev3_vm::SensorKind::Gyro,
        "infrared" => ev3_vm::SensorKind::Infrared,
        _ => ev3_vm::SensorKind::None,
    }
}

pub fn brick_button(s: &str) -> Option<ev3_vm::BrickButton> {
    use ev3_vm::BrickButton::*;
    Some(match s {
        "up" => Up,
        "enter" | "center" => Enter,
        "down" => Down,
        "right" => Right,
        "left" => Left,
        "back" => Back,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(name: &str) -> String {
        std::fs::read_to_string(format!("{}/../../examples/{name}.ev3s", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }
    const EXAMPLES: [&str; 4] = ["hello", "motor_touch", "dino", "fishing"];

    #[test]
    fn check_reports_errors_with_location_and_node() {
        let out = check("var a = 0\na = b + 1\n", Lang::En);
        assert!(!out.ok);
        assert!(out.parsed);
        let d = &out.diagnostics[0];
        assert_eq!(d.severity, "error");
        assert_eq!((d.line, d.col), (2, 5));
        assert!(d.message.contains('b'), "{}", d.message);
        let zh = check("var a = 0\na = b + 1\n", Lang::ZhHant);
        assert_ne!(zh.diagnostics[0].message, d.message);
        let syn = check("repeat 3\n    wait 1\n", Lang::En);
        assert!(!syn.parsed && !syn.ok);
        for e in EXAMPLES {
            assert!(check(&example(e), Lang::En).ok, "{e}");
        }
    }

    #[test]
    fn format_canonicalises() {
        let out = format("var  a=1\nif a==1 :\n  wait 1\n", Lang::En);
        assert_eq!(out.text.as_deref(), Some("var a = 1\n\nif a == 1:\n    wait 1\n"));
        assert!(format("if :\n", Lang::En).text.is_none());
    }

    #[test]
    fn compile_examples_and_errors() {
        for e in EXAMPLES {
            let (out, bytes) = compile(&example(e), Lang::En);
            assert!(out.ok, "{e}: {:?}", out.diagnostics);
            assert_eq!(&bytes[0..4], b"LEGO", "{e}");
        }
        let (out, bytes) = compile("wait x\n", Lang::En);
        assert!(!out.ok && bytes.is_empty());
        assert_eq!(out.diagnostics[0].line, 1);
    }

    #[test]
    fn export_and_import_round_trip() {
        let (out, bytes) = export_ev3(&example("motor_touch"), "Motor Touch", Lang::En);
        assert!(out.ok, "{:?}", out);
        assert!(out.block_count > 5);
        let imp = import_ev3(&bytes);
        assert!(imp.error.is_none(), "{:?}", imp.error);
        let text = imp.text.unwrap();
        assert!(text.contains("motor.B.on(50)"), "{text}");
        assert!(import_ev3(b"not a zip").error.is_some());
        let (bad, b) = export_ev3("x = 1\n", "P", Lang::En);
        assert!(!bad.ok && b.is_empty() && !bad.diagnostics.is_empty());
    }

    #[test]
    fn text_blocks_text_is_identity_for_examples() {
        for e in EXAMPLES {
            let src = example(e);
            let tb = text_to_blocks(&src, None, Lang::En);
            let doc = tb.doc.expect("parses");
            // through JSON like the frontend does
            let json = serde_json::to_string(&doc).unwrap();
            let doc2: BlocksDoc = serde_json::from_str(&json).unwrap();
            let back = blocks_to_text(&doc2, Lang::En);
            assert_eq!(back.text, src, "{e}");
            assert!(back.diagnostics.iter().all(|d| d.severity != "error"), "{e}: {:?}", back.diagnostics);
        }
    }

    #[test]
    fn block_ids_on_diagnostics() {
        let tb = text_to_blocks("var a = 0\nwait a + True\n", None, Lang::En);
        assert!(tb.doc.is_some());
        let d = tb.diagnostics.iter().find(|d| d.severity == "error").expect("type error");
        assert!(d.block_id.as_deref().is_some_and(|b| b.starts_with('b')), "{d:?}");
        assert!(tb.id_map.values().any(|b| Some(b) == d.block_id.as_ref()));
        let back = blocks_to_text(tb.doc.as_ref().unwrap(), Lang::En);
        let d2 = back.diagnostics.iter().find(|d| d.severity == "error").expect("type error after blocks");
        assert!(d2.block_id.is_some(), "{d2:?}");
    }

    #[test]
    fn simulate_hello() {
        let (out, rbf) = compile(&example("hello"), Lang::En);
        assert!(out.ok);
        let cfg = SimConfig { motor_types: vec!["Large".into(); 4], program_name: "hello".into(), instructions_per_second: None };
        let mut vm = ev3_vm::Vm::new(&rbf, vm_config(&cfg, None)).unwrap();
        vm.run_until(1.0);
        let lcd = lcd_bytes(vm.lcd());
        assert_eq!(lcd.len(), 178 * 128);
        assert!(lcd.iter().filter(|&&b| b == 1).count() > 50);
    }

    #[test]
    fn ports_are_inferred() {
        use ev3_blocks::{MotorDevice as M, SensorDevice as S};
        let p = infer_ports(&example("fishing")).unwrap();
        assert_eq!(p.motors, [M::None, M::Large, M::Large, M::None]);
        assert_eq!(p.sensors, [S::Touch, S::Touch, S::None, S::None]);
        let p = infer_ports(&example("motor_touch")).unwrap();
        assert_eq!(p.motors, [M::None, M::Large, M::None, M::None]);
        assert_eq!(p.sensors, [S::Touch, S::None, S::None, S::None]);
        let p = infer_ports(&example("dino")).unwrap();
        assert_eq!(p, ev3_blocks::Ports::default());
        assert!(infer_ports("if :\n").is_none());
        let json = serde_json::to_string(&infer_ports(&example("fishing"))).unwrap();
        assert_eq!(json, r#"{"motors":["none","large","large","none"],"sensors":["touch","touch","none","none"]}"#);
    }
}
