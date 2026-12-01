//! Positions of top-level stacks that have no stored layout. Block sizes are estimated (the zelos
//! renderer's real sizes are only known in the browser), generously, so stacks do not overlap.

use crate::catalog::{self, Arg, Shape, MESSAGES};
use crate::{Layout, Pos};
use serde_json::Value;

const MARGIN: f64 = 40.0;
const COL_GAP: f64 = 72.0;
const ROW_GAP: f64 = 56.0;

fn text_width(s: &str) -> f64 {
    s.chars()
        .map(|c| if c.is_ascii() { if c == ' ' { 5.0 } else { 9.0 } } else { 17.0 })
        .sum()
}

/// Width of the fixed words of a block (the wider of both languages).
fn label_width(ty: &str) -> f64 {
    let Some(s) = catalog::spec(ty) else { return 80.0 };
    let mut best: f64 = 0.0;
    for lang in 0..2 {
        let mut w = 0.0;
        for (msg, _) in s.lines {
            let text = MESSAGES
                .iter()
                .find(|m| m.0 == *msg)
                .map(|m| if lang == 0 { m.1 } else { m.2 })
                .unwrap_or("");
            let mut clean = String::new();
            let mut chars = text.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '%' && chars.peek().is_some_and(|d| d.is_ascii_digit()) {
                    while chars.peek().is_some_and(|d| d.is_ascii_digit()) {
                        chars.next();
                    }
                } else {
                    clean.push(c);
                }
            }
            w = f64::max(w, text_width(&clean));
        }
        best = best.max(w);
    }
    best
}

fn field_width(b: &Value, name: &str, a: &Arg) -> f64 {
    let v = &b["fields"][name];
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    match a {
        Arg::Drop(_, opts) | Arg::DropAny(_, opts) => {
            // label of the selected option (longest label of both languages)
            let label = opts.iter().find(|o| o.0 == s).map(|o| o.1).unwrap_or("");
            let w = MESSAGES
                .iter()
                .find(|m| m.0 == label)
                .map(|m| text_width(m.1).max(text_width(m.2)))
                .unwrap_or_else(|| text_width(label).max(text_width(&s)));
            w + 36.0
        }
        Arg::Text(..) | Arg::Var(..) => text_width(&s).max(16.0) + 28.0,
        Arg::Num(..) => text_width(&s).max(16.0) + 28.0,
        Arg::Label(_) => text_width(&s),
        _ => 0.0,
    }
}

/// (width, height) of a value block (reporter).
fn expr_size(b: &Value) -> (f64, f64) {
    let ty = b["type"].as_str().unwrap_or("");
    let Some(s) = catalog::spec(ty) else { return (80.0, 40.0) };
    if ty == "ev3_number" || ty == "ev3_text" {
        let f = if ty == "ev3_number" { "NUM" } else { "TEXT" };
        let a = s.args().next().copied().unwrap_or(Arg::Label(""));
        return (field_width(b, f, &a).max(40.0), 40.0);
    }
    let (w, h) = items_size(b, s.args());
    (w + label_width(ty) + 24.0, h.max(40.0))
}

/// Total width and the tallest item of the fields/inputs of one block.
fn items_size<'a>(b: &Value, args: impl Iterator<Item = &'a Arg>) -> (f64, f64) {
    let mut w = 0.0;
    let mut h: f64 = 0.0;
    for a in args {
        match a {
            Arg::Input(name, check, _) => {
                let inp = &b["inputs"][*name];
                let target = if inp["block"].is_object() { &inp["block"] } else { &inp["shadow"] };
                let (iw, ih) = if target.is_object() {
                    expr_size(target)
                } else if *check == catalog::Check::Boolean {
                    (56.0, 32.0)
                } else {
                    (48.0, 32.0)
                };
                w += iw + 10.0;
                h = h.max(ih + 8.0);
            }
            Arg::Body(_) => {}
            a => {
                let name = match a {
                    Arg::Drop(n, _) | Arg::DropAny(n, _) | Arg::Var(n, _) | Arg::Text(n, _) | Arg::Num(n, _) | Arg::Label(n) => *n,
                    _ => "",
                };
                w += field_width(b, name, a) + 10.0;
                h = h.max(40.0);
            }
        }
    }
    (w, h)
}

fn chain_size(first: Option<&Value>) -> (f64, f64) {
    let mut w: f64 = 0.0;
    let mut h = 0.0;
    let mut cur = first;
    while let Some(b) = cur {
        let (bw, bh) = stmt_size(b);
        w = w.max(bw);
        h += bh;
        cur = b.get("next").and_then(|n| n.get("block"));
    }
    (w, h)
}

fn stmt_size(b: &Value) -> (f64, f64) {
    let ty = b["type"].as_str().unwrap_or("");
    let Some(s) = catalog::spec(ty) else { return (200.0, 56.0) };
    let (iw, ih) = items_size(b, s.args());
    let mut w = label_width(ty) + iw + 32.0;
    if ty == "ev3_call" {
        let n = b["extraState"]["name"].as_str().unwrap_or("");
        let params = b["extraState"]["params"].as_array().map(|a| a.len()).unwrap_or(0);
        w += text_width(n) + params as f64 * 70.0;
    }
    let head = match s.shape {
        Shape::Hat | Shape::VarsHat => 80.0,
        _ => f64::max(56.0, ih + 16.0),
    };
    let mut h = head;
    for a in s.args() {
        if let Arg::Body(name) = a {
            let (bw, bh) = chain_size(b["inputs"][*name].get("block"));
            w = w.max(bw + 24.0);
            h += bh.max(32.0) + 40.0;
        }
    }
    (w, h)
}

fn stack_size(b: &Value) -> (f64, f64) {
    let (w, h) = stmt_size(b);
    let (cw, ch) = chain_size(b.get("next").and_then(|n| n.get("block")));
    (w.max(cw), h + ch)
}

/// Positions for `stacks` (layout key, top block) in order.
pub(crate) fn place(stacks: &[(String, Value)], layout: Option<&Layout>) -> Vec<Pos> {
    let sizes: Vec<(f64, f64)> = stacks.iter().map(|(_, b)| stack_size(b)).collect();
    let mut out: Vec<Option<Pos>> =
        stacks.iter().map(|(k, _)| layout.and_then(|l| l.stacks.get(k)).copied()).collect();
    let known_right = out
        .iter()
        .zip(&sizes)
        .filter_map(|(p, s)| p.map(|p| p.x + s.0))
        .fold(f64::NEG_INFINITY, f64::max);
    if known_right.is_finite() {
        // Some stacks have stored positions: put the new ones in a column to their right.
        let x = known_right + COL_GAP;
        let mut y = MARGIN;
        for (i, p) in out.iter_mut().enumerate() {
            if p.is_none() {
                *p = Some(Pos { x, y });
                y += sizes[i].1 + ROW_GAP;
            }
        }
    } else {
        // Columns: [vars, defs...] | main | thread | thread ...
        let mut cols: Vec<Vec<usize>> = vec![vec![], vec![]];
        for (i, (k, _)) in stacks.iter().enumerate() {
            if k == "vars" || k.starts_with("def:") {
                cols[0].push(i);
            } else if k == "main" {
                cols[1].push(i);
            } else {
                cols.push(vec![i]);
            }
        }
        let mut x = MARGIN;
        for col in cols.iter().filter(|c| !c.is_empty()) {
            let mut y = MARGIN;
            let mut w: f64 = 0.0;
            for &i in col {
                out[i] = Some(Pos { x, y });
                y += sizes[i].1 + ROW_GAP;
                w = w.max(sizes[i].0);
            }
            x += w + COL_GAP;
        }
    }
    out.into_iter().map(|p| p.unwrap_or_default()).collect()
}
