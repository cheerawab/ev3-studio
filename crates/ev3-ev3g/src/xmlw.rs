//! XML text helpers: attribute escaping, file framing (BOM + CRLF) and re-emitting preserved
//! EV3-G XML (`Unsupported` statements) with fresh ids and sequence wires.

use crate::diagram::{Ids, RawItem};
use std::ops::Range;

/// Escapes an attribute value.
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\n' => o.push_str("&#xA;"),
            '\r' => o.push_str("&#xD;"),
            '\t' => o.push_str("&#x9;"),
            _ => o.push(c),
        }
    }
    o
}

/// UTF-8 BOM + CRLF line endings, like files saved by EV3-G.
pub fn frame(lines: &[String]) -> String {
    let mut s = String::from("\u{feff}");
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            s.push_str("\r\n");
        }
        s.push_str(l);
    }
    s
}

/// Strips a UTF-8 BOM.
pub fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

const WRAP_OPEN: &str = "<r>";

fn elements<'a, 'i>(doc: &'a roxmltree::Document<'i>) -> Vec<roxmltree::Node<'a, 'i>> {
    doc.root_element()
        .children()
        .filter(|n| n.is_element())
        .collect()
}

/// Terminals that belong to the element itself (direct `Terminal` children and the ones inside
/// direct `ConfigurableMethodTerminal` children), not to nested diagrams.
pub fn direct_terminals<'a, 'i>(el: roxmltree::Node<'a, 'i>) -> Vec<roxmltree::Node<'a, 'i>> {
    let mut out = vec![];
    for ch in el.children().filter(|n| n.is_element()) {
        match ch.tag_name().name() {
            "Terminal" => out.push(ch),
            "ConfigurableMethodTerminal" => out.extend(
                ch.children()
                    .filter(|n| n.is_element() && n.tag_name().name() == "Terminal"),
            ),
            _ => {}
        }
    }
    out
}

fn bounds(el: roxmltree::Node) -> Option<[i32; 4]> {
    let v: Vec<i32> = el
        .attribute("Bounds")?
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
}

impl RawItem {
    /// Builds a preserved item from the XML kept in an `Unsupported` statement.
    pub(crate) fn from_xml(xml: &str, ids: &mut Ids) -> Option<RawItem> {
        let wrapped = format!("{WRAP_OPEN}{xml}</r>");
        let doc = roxmltree::Document::parse(&wrapped).ok()?;
        let els = elements(&doc);
        let first = *els.first()?;
        let is_switch =
            els.len() == 2 && els[1].tag_name().name() == "ConfigurableFlatCaseStructure";
        if !is_switch && els.len() != 1 {
            return None;
        }
        let b0 = bounds(first).unwrap_or([0, 0, 75, 91]);
        let (w, h) = if is_switch {
            let b1 = bounds(els[1]).unwrap_or([0, 0, 223, 348]);
            (b0[2] + b1[2], b1[3])
        } else {
            (b0[2], b0[3])
        };
        let out_el = if is_switch { els[1] } else { first };
        let has_seq_out = direct_terminals(out_el)
            .iter()
            .any(|t| t.attribute("Id") == Some("SequenceOut"));
        let id = ids.node();
        let id2 = if is_switch { ids.node() } else { String::new() };
        Some(RawItem {
            xml: xml.to_string(),
            is_switch,
            id,
            id2,
            w: w.max(75),
            h: h.max(91),
            x: 0,
            y: 0,
            has_seq_out,
            seq_in: None,
            seq_out: None,
        })
    }
}

/// Re-emits preserved XML: new ids, new position, old `Wire` attributes of the element's own
/// terminals removed, new sequence wires added. Nested diagrams are kept unchanged.
pub(crate) fn rewrite_raw(r: &RawItem) -> String {
    let wrapped = format!("{WRAP_OPEN}{}</r>", r.xml);
    let Ok(doc) = roxmltree::Document::parse(&wrapped) else {
        return r.xml.clone();
    };
    let els = elements(&doc);
    let mut edits: Vec<(Range<usize>, String)> = vec![];
    let orig0 = els
        .first()
        .and_then(|e| bounds(*e))
        .unwrap_or([0, 0, 75, 91]);
    for (k, el) in els.iter().enumerate() {
        let new_id = if r.is_switch && k == 1 { &r.id2 } else { &r.id };
        if let Some(a) = el.attribute_node("Id") {
            edits.push((a.range_value(), new_id.clone()));
        }
        if let (Some(a), Some(b)) = (el.attribute_node("Bounds"), bounds(*el)) {
            let (x, y) = (r.x + (b[0] - orig0[0]), r.y + (b[1] - orig0[1]));
            edits.push((a.range_value(), format!("{x} {y} {} {}", b[2], b[3])));
        }
        if r.is_switch {
            if let Some(a) = el.attribute_node("PairedStructure") {
                edits.push((a.range_value(), r.id2.clone()));
            }
            if let Some(a) = el.attribute_node("PairedConfigurableMethodCall") {
                edits.push((a.range_value(), r.id.clone()));
            }
        }
        for t in direct_terminals(*el) {
            if let Some(a) = t.attribute_node("Wire") {
                let rg = a.range();
                edits.push((rg.start.saturating_sub(1)..rg.end, String::new()));
            }
            let w = match t.attribute("Id") {
                Some("SequenceIn") if k == 0 => r.seq_in.as_ref(),
                Some("SequenceOut") if !r.is_switch || k == 1 => r.seq_out.as_ref(),
                _ => None,
            };
            if let (Some(w), Some(d)) = (w, t.attribute_node("Direction")) {
                let end = d.range().end;
                edits.push((end..end, format!(" Wire=\"{w}\"")));
            }
        }
    }
    edits.sort_by_key(|(rg, _)| (rg.start, rg.end));
    let mut out = String::with_capacity(r.xml.len() + 64);
    let mut pos = WRAP_OPEN.len();
    for (rg, rep) in edits {
        if rg.start < pos {
            continue;
        }
        out.push_str(&wrapped[pos..rg.start]);
        out.push_str(&rep);
        pos = rg.end;
    }
    let end = wrapped.len() - "</r>".len();
    out.push_str(&wrapped[pos..end]);
    out
}
