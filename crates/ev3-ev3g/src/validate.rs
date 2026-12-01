//! Structural validator for `.ev3p` / `.ev3` files (port of `py-generator/check.py`, plus
//! recipe, equation, switch/loop and project checks).
//!
//! `problems` are errors that make a file invalid (a real file saved by EV3-G never has
//! them). `warnings` are things real EV3-G files may contain but our exporter never writes
//! (disconnected blocks, ids reused across scopes, targets outside our recipe table,
//! Activity files, ...). Exported files must have neither.

use crate::equation;
use crate::recipes::{self, MATH};
use crate::xmlw::{direct_terminals, strip_bom};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub problems: Vec<String>,
    pub warnings: Vec<String>,
    /// Block diagrams (root, loop bodies, switch cases).
    pub scopes: usize,
    /// Elements with an Id (blocks, built-ins, structures, sequence nodes).
    pub nodes: usize,
    pub wires: usize,
    /// User-visible blocks (method calls, waits, loops, switch selectors, start blocks).
    pub blocks: usize,
    /// Distinct targets used (escaped form).
    pub targets: Vec<String>,
}

impl ValidationReport {
    /// No structural problems.
    pub fn is_ok(&self) -> bool {
        self.problems.is_empty()
    }
    /// No problems and no warnings (required for exported files).
    pub fn is_clean(&self) -> bool {
        self.problems.is_empty() && self.warnings.is_empty()
    }
    fn merge(&mut self, prefix: &str, o: ValidationReport) {
        self.problems
            .extend(o.problems.into_iter().map(|p| format!("{prefix}{p}")));
        self.warnings
            .extend(o.warnings.into_iter().map(|p| format!("{prefix}{p}")));
        self.scopes += o.scopes;
        self.nodes += o.nodes;
        self.wires += o.wires;
        self.blocks += o.blocks;
        for t in o.targets {
            if !self.targets.contains(&t) {
                self.targets.push(t);
            }
        }
    }
}

/// One token of a wire's `Joints` attribute.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Joint {
    /// `N(node:terminal)` (terminal id kept escaped, as in the Terminal's Id attribute)
    N(String, String),
    V(f64),
    H(f64),
    B(usize),
}

/// Parses `N(n1:SequenceOut) v(22) h(101) N(n2:x) B(0) ...`.
pub(crate) fn parse_joints(s: &str) -> Result<Vec<Joint>, String> {
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if i + 1 >= cs.len() || cs[i + 1] != '(' {
            return Err(format!(
                "bad joint at `{}`",
                cs[i..].iter().take(12).collect::<String>()
            ));
        }
        i += 2;
        let mut body = String::new();
        while i < cs.len() && cs[i] != ')' {
            if cs[i] == '\\' && i + 1 < cs.len() {
                body.push(cs[i]);
                body.push(cs[i + 1]);
                i += 2;
                continue;
            }
            body.push(cs[i]);
            i += 1;
        }
        if i >= cs.len() {
            return Err("unterminated joint".into());
        }
        i += 1;
        match c {
            'N' => {
                let (n, t) = body
                    .split_once(':')
                    .ok_or_else(|| format!("bad node joint `{body}`"))?;
                if n.is_empty()
                    || n.contains(|c: char| c.is_whitespace() || c == '(')
                    || t.is_empty()
                {
                    return Err(format!("bad node joint `{body}`"));
                }
                out.push(Joint::N(n.to_string(), t.to_string()));
            }
            'v' => out.push(Joint::V(
                body.trim().parse().map_err(|_| format!("bad v({body})"))?,
            )),
            'h' => out.push(Joint::H(
                body.trim().parse().map_err(|_| format!("bad h({body})"))?,
            )),
            'B' => out.push(Joint::B(
                body.trim().parse().map_err(|_| format!("bad B({body})"))?,
            )),
            _ => return Err(format!("unknown joint `{c}`")),
        }
    }
    Ok(out)
}

pub(crate) fn wire_ends(joints: &[Joint]) -> Vec<(String, String)> {
    joints
        .iter()
        .filter_map(|j| match j {
            Joint::N(n, t) => Some((n.clone(), t.clone())),
            _ => None,
        })
        .collect()
}

/// Nodes and wires of one diagram.
pub(crate) struct ScopeNodes<'a, 'i> {
    pub nodes: Vec<(String, roxmltree::Node<'a, 'i>)>,
    pub builtin: Vec<String>,
    pub wires: Vec<(String, roxmltree::Node<'a, 'i>)>,
}

pub(crate) fn scope_nodes<'a, 'i>(container: roxmltree::Node<'a, 'i>) -> ScopeNodes<'a, 'i> {
    let mut s = ScopeNodes {
        nodes: vec![],
        builtin: vec![],
        wires: vec![],
    };
    for ch in container.children().filter(|n| n.is_element()) {
        let t = ch.tag_name().name();
        if t == "Wire" {
            s.wires
                .push((ch.attribute("Id").unwrap_or("").to_string(), ch));
        } else if t.ends_with("BuiltInMethod") {
            for b in ch.children().filter(|n| n.is_element()) {
                if let Some(id) = b.attribute("Id") {
                    s.nodes.push((id.to_string(), b));
                    s.builtin.push(id.to_string());
                }
            }
        } else if t == "Terminal" || t.ends_with(".Case") {
        } else if let Some(id) = ch.attribute("Id") {
            s.nodes.push((id.to_string(), ch));
        }
    }
    s
}

struct V {
    rep: ValidationReport,
    all_ids: HashMap<String, String>,
    targets: BTreeSet<String>,
}

/// Validates the text of one `.ev3p` program.
pub fn validate_ev3p(xml: &str) -> ValidationReport {
    let mut v = V {
        rep: ValidationReport::default(),
        all_ids: HashMap::new(),
        targets: BTreeSet::new(),
    };
    let doc = match roxmltree::Document::parse(strip_bom(xml)) {
        Ok(d) => d,
        Err(e) => {
            v.rep.problems.push(format!("XML error: {e}"));
            return v.rep;
        }
    };
    let Some(bd) = doc.descendants().find(|n| n.has_tag_name("BlockDiagram")) else {
        v.rep.problems.push("no BlockDiagram".into());
        return v.rep;
    };
    v.scope(bd, "root");
    v.rep.targets = v.targets.into_iter().collect();
    v.rep
}

impl V {
    fn scope(&mut self, container: roxmltree::Node, name: &str) {
        self.rep.scopes += 1;
        let s = scope_nodes(container);
        let mut nodes: HashMap<&str, roxmltree::Node> = HashMap::new();
        for (id, n) in &s.nodes {
            if nodes.insert(id.as_str(), *n).is_some() {
                self.rep
                    .problems
                    .push(format!("{name}: duplicate node id {id}"));
            }
        }
        let mut wires: HashMap<&str, roxmltree::Node> = HashMap::new();
        for (id, w) in &s.wires {
            if wires.insert(id.as_str(), *w).is_some() {
                self.rep
                    .problems
                    .push(format!("{name}: duplicate wire id {id}"));
            }
        }
        // terminal Wire attributes
        let mut termw: HashMap<String, Vec<(String, String, String)>> = HashMap::new();
        for (nid, n) in &s.nodes {
            for t in direct_terminals(*n) {
                if let Some(w) = t.attribute("Wire") {
                    termw.entry(w.to_string()).or_default().push((
                        nid.clone(),
                        t.attribute("Id").unwrap_or("").to_string(),
                        t.attribute("Direction").unwrap_or("").to_string(),
                    ));
                }
            }
        }
        for (wid, w) in &s.wires {
            let joints = match parse_joints(w.attribute("Joints").unwrap_or("")) {
                Ok(j) => j,
                Err(e) => {
                    self.rep.problems.push(format!("{name}: wire {wid}: {e}"));
                    continue;
                }
            };
            let ends = wire_ends(&joints);
            if ends.len() < 2 {
                self.rep
                    .problems
                    .push(format!("{name}: wire {wid} has {} ends", ends.len()));
            }
            for (k, (nid, tid)) in ends.iter().enumerate() {
                let Some(node) = nodes.get(nid.as_str()) else {
                    self.rep
                        .problems
                        .push(format!("{name}: wire {wid} -> missing node {nid}"));
                    continue;
                };
                let term = direct_terminals(*node)
                    .into_iter()
                    .find(|t| t.attribute("Id") == Some(tid.as_str()));
                let Some(term) = term else {
                    self.rep
                        .problems
                        .push(format!("{name}: wire {wid} -> {nid} has no terminal {tid}"));
                    continue;
                };
                if term.attribute("Wire") != Some(wid.as_str()) {
                    self.rep.problems.push(format!(
                        "{name}: wire {wid} end {nid}:{tid} lacks Wire attr"
                    ));
                }
                let want = if k == 0 { "Output" } else { "Input" };
                if term.attribute("Direction") != Some(want) {
                    self.rep.problems.push(format!(
                        "{name}: wire {wid} end {nid}:{tid} should be an {want}"
                    ));
                }
            }
        }
        for (wid, lst) in &termw {
            if !wires.contains_key(wid.as_str()) {
                self.rep.problems.push(format!(
                    "{name}: terminal refers to missing wire {wid} {lst:?}"
                ));
            }
            if lst.iter().filter(|(_, _, d)| d == "Output").count() > 1 {
                self.rep
                    .problems
                    .push(format!("{name}: wire {wid} has several sources"));
            }
        }
        let has_stop_block = s
            .nodes
            .iter()
            .any(|(_, n)| n.attribute("Target") == Some("StopBlock\\.vix"));
        for (nid, n) in &s.nodes {
            let t = n.tag_name().name();
            if t == "StartBlock"
                || t == "SequenceNode"
                || t == "ConfigurableFlatCaseStructure"
                || nid == "n0"
            {
                continue;
            }
            let si = direct_terminals(*n)
                .into_iter()
                .find(|x| x.attribute("Id") == Some("SequenceIn"));
            let wired = si.and_then(|x| x.attribute("Wire")).is_some();
            if !wired && !(has_stop_block && s.builtin.contains(nid)) {
                self.rep.warnings.push(format!(
                    "{name}: node {nid} {} is not connected (no SequenceIn wire)",
                    n.attribute("Target").unwrap_or(t)
                ));
            }
        }
        self.rep.nodes += s.nodes.len();
        self.rep.wires += s.wires.len();
        for (nid, _) in &s.nodes {
            if ["n0", "n1", "Output", "Input"].contains(&nid.as_str()) {
                continue;
            }
            if let Some(prev) = self.all_ids.get(nid) {
                self.rep
                    .warnings
                    .push(format!("id {nid} used in {prev} and {name}"));
            } else {
                self.all_ids.insert(nid.clone(), name.to_string());
            }
        }
        for (nid, n) in &s.nodes {
            self.node(name, nid, *n, &nodes, s.builtin.contains(nid));
        }
    }

    fn node(
        &mut self,
        name: &str,
        nid: &str,
        n: roxmltree::Node,
        nodes: &HashMap<&str, roxmltree::Node>,
        builtin: bool,
    ) {
        let tag = n.tag_name().name();
        if let Some(target) = n.attribute("Target") {
            self.targets.insert(target.to_string());
            if !builtin {
                self.rep.blocks += 1;
            }
            match recipes::find(target) {
                None => self.rep.warnings.push(format!(
                    "{name}: {nid}: target {target} is not in the recipe table"
                )),
                Some(r) => {
                    let mut have: Vec<&str> = direct_terminals(n)
                        .iter()
                        .filter_map(|t| t.attribute("Id"))
                        .filter(|i| *i != "SequenceIn" && *i != "SequenceOut")
                        .collect();
                    let mut want: Vec<&str> = r.terms.iter().map(|t| t.id).collect();
                    have.sort();
                    want.sort();
                    if have != want {
                        self.rep.warnings.push(format!("{name}: {nid} {target}: terminals {have:?} differ from recipe {want:?}"));
                    }
                }
            }
            if target == MATH {
                let eq = direct_terminals(n)
                    .into_iter()
                    .find(|t| t.attribute("Id") == Some("Equation"))
                    .and_then(|t| t.parent())
                    .and_then(|p| p.attribute("ConfiguredValue"));
                match eq {
                    Some(e) => {
                        if let Err(err) = equation::parse(e) {
                            self.rep
                                .problems
                                .push(format!("{name}: {nid}: equation `{e}`: {err}"));
                        }
                    }
                    None => self
                        .rep
                        .problems
                        .push(format!("{name}: {nid}: Math block without equation")),
                }
            }
        }
        match tag {
            "StartBlock" => self.rep.blocks += 0,
            "PairedConfigurableMethodCall" => {
                let ps = n.attribute("PairedStructure").unwrap_or("");
                match nodes.get(ps) {
                    Some(st) if st.tag_name().name() == "ConfigurableFlatCaseStructure" => {
                        if st.attribute("PairedConfigurableMethodCall") != Some(nid) {
                            self.rep.problems.push(format!(
                                "{name}: switch {ps} does not point back to selector {nid}"
                            ));
                        }
                    }
                    _ => self.rep.problems.push(format!(
                        "{name}: selector {nid} pairs with missing structure `{ps}`"
                    )),
                }
            }
            "ConfigurableFlatCaseStructure" => {
                let cases: Vec<roxmltree::Node> = n
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name().ends_with(".Case"))
                    .collect();
                if cases.is_empty() {
                    self.rep
                        .problems
                        .push(format!("{name}: switch {nid} has no cases"));
                }
                let def = n.attribute("Default").unwrap_or("");
                if !cases.iter().any(|c| c.attribute("Id") == Some(def)) {
                    self.rep.problems.push(format!(
                        "{name}: switch {nid} default `{def}` is not a case"
                    ));
                }
                let sel = n.attribute("PairedConfigurableMethodCall").unwrap_or("");
                if !nodes.contains_key(sel) {
                    self.rep.problems.push(format!(
                        "{name}: switch {nid} pairs with missing selector `{sel}`"
                    ));
                }
                for c in cases {
                    let sub = format!("{name}/S{nid}:{}", c.attribute("Pattern").unwrap_or(""));
                    self.scope(c, &sub);
                }
            }
            "ConfigurableWhileLoop" => {
                self.rep.blocks += 1;
                let kinds: Vec<&str> = n
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name().ends_with("BuiltInMethod"))
                    .filter_map(|c| c.attribute("CallType"))
                    .collect();
                for k in ["LoopIndex", "StopCondition"] {
                    if !kinds.contains(&k) {
                        self.rep
                            .problems
                            .push(format!("{name}: loop {nid} has no {k}"));
                    }
                }
                let sub = format!("{name}/L{}", n.attribute("InterruptName").unwrap_or(nid));
                self.scope(n, &sub);
            }
            _ => {}
        }
    }
}

fn x3_type_of_target(t: &str) -> Option<&'static str> {
    let t = t.strip_prefix("X3\\.Lib:Global")?;
    let t = t.strip_prefix("Get").or_else(|| t.strip_prefix("Set"))?;
    Some(match t {
        "Single" => "X3Numeric",
        "Boolean" => "X3Boolean",
        "String" => "X3String",
        "NumericArray" => "X3NumericArray",
        "BooleanArray" => "X3BooleanArray",
        _ => return None,
    })
}

/// Variables used by a program: (name, X3 type) from Global Get/Set blocks.
pub(crate) fn used_variables(xml: &str) -> Vec<(String, String)> {
    let Ok(doc) = roxmltree::Document::parse(strip_bom(xml)) else {
        return vec![];
    };
    let mut out: Vec<(String, String)> = vec![];
    for n in doc.descendants().filter(|n| n.is_element()) {
        let Some(ty) = n.attribute("Target").and_then(x3_type_of_target) else {
            continue;
        };
        let name = direct_terminals(n)
            .into_iter()
            .find(|t| t.attribute("Id") == Some("name"))
            .and_then(|t| t.parent())
            .and_then(|p| p.attribute("ConfiguredValue"))
            .unwrap_or("");
        if !name.is_empty() && !out.iter().any(|(n2, t2)| n2 == name && t2 == ty) {
            out.push((name.to_string(), ty.to_string()));
        }
    }
    out
}

/// Validates a whole `.ev3` project (zip).
pub fn validate_ev3(zip_bytes: &[u8]) -> ValidationReport {
    let mut rep = ValidationReport::default();
    let files = match crate::project::read_zip(zip_bytes) {
        Ok(f) => f,
        Err(e) => {
            rep.problems.push(format!("zip error: {e}"));
            return rep;
        }
    };
    for (n, _) in &files {
        if n.contains('/') || n.contains('\\') {
            rep.problems.push(format!("{n}: not at the zip root"));
        }
        if n == "Activity.x3a" || n == "ActivityAssets.laz" {
            rep.warnings.push(format!(
                "{n}: Activity files crash EV3-G on large programs (VERIFIED.md)"
            ));
        }
    }
    for f in ["___ProjectTitle", "___CopyrightYear"] {
        if !files.iter().any(|(n, _)| n == f) {
            rep.warnings.push(format!("{f} missing"));
        }
    }
    let Some((_, proj)) = files.iter().find(|(n, _)| n == "Project.lvprojx") else {
        rep.problems.push("Project.lvprojx missing".into());
        return rep;
    };
    let proj = String::from_utf8_lossy(proj).to_string();
    let doc = match roxmltree::Document::parse(strip_bom(&proj)) {
        Ok(d) => d,
        Err(e) => {
            rep.problems
                .push(format!("Project.lvprojx: XML error: {e}"));
            return rep;
        }
    };
    for n in doc.descendants().filter(|n| n.is_element()) {
        let tag = n.tag_name().name();
        let refers_activity = match tag {
            "SourceFileReference" => n
                .attribute("StoragePath")
                .is_some_and(|p| p.starts_with("Activity")),
            "DefinitionReference" | "Namespace" => n
                .attribute("Name")
                .is_some_and(|p| p.starts_with("Activity")),
            _ => false,
        };
        if refers_activity {
            rep.warnings.push(format!(
                "Project.lvprojx: {tag} {} refers to the Activity",
                n.attribute("Name").unwrap_or("")
            ));
        }
    }
    let referenced = crate::project::referenced_programs(&proj).unwrap_or_default();
    let declared = crate::project::declared_variables(&proj).unwrap_or_default();
    for r in &referenced {
        if !files.iter().any(|(n, _)| n == r) {
            rep.problems
                .push(format!("Project.lvprojx references missing {r}"));
        }
    }
    for (n, data) in &files {
        if !n.to_ascii_lowercase().ends_with(".ev3p") {
            continue;
        }
        if !referenced.contains(n) {
            rep.problems
                .push(format!("{n} is not referenced by Project.lvprojx"));
        }
        let Ok(text) = String::from_utf8(data.clone()) else {
            rep.problems.push(format!("{n}: not UTF-8"));
            continue;
        };
        rep.merge(&format!("{n}: "), validate_ev3p(&text));
        for (var, ty) in used_variables(&text) {
            match declared.iter().find(|(d, _)| *d == var) {
                None => rep.problems.push(format!(
                    "{n}: variable `{var}` is not declared in Project.lvprojx"
                )),
                Some((_, dt))
                    if *dt != ty && !declared.iter().any(|(d, t)| *d == var && *t == ty) =>
                {
                    rep.problems.push(format!(
                        "{n}: variable `{var}` is used as {ty} but declared as {dt}"
                    ));
                }
                _ => {}
            }
        }
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joints() {
        let j =
            parse_joints("N(n10:Color) v(22) h(101) N(n12:valueIn) B(0) v(30) h(326) N(n15:Size)")
                .unwrap();
        assert_eq!(wire_ends(&j).len(), 3);
        let j = parse_joints("N(n5:Timer\\ Value) N(n6:Time\\ \\(500\\ ms\\))").unwrap();
        assert_eq!(wire_ends(&j)[1].1, "Time\\ \\(500\\ ms\\)");
        assert!(parse_joints("N(n1 N(n2:x)").is_err());
        assert!(parse_joints("Q(1)").is_err());
    }
}
