//! EV3-G block diagram model used by the exporter: blocks, loops, switches, data wires,
//! layout and XML rendering (port of `ev3lib.py` `_render_chain` / `_render_loop` /
//! `_render_switch`).

use crate::recipes::{self, Recipe, SEQ_TYPE, WIRED_TEXT};
use crate::xmlw::esc;

pub(crate) const CHAIN_Y: i32 = 41;
pub(crate) const BLOCK_H: i32 = 91;

/// Node / wire id allocator. One counter for the whole program (ids are unique everywhere,
/// except the per-loop `n0`/`n1` built-ins, exactly like the generated files that opened).
pub(crate) struct Ids {
    n: u32,
}

impl Ids {
    pub fn new() -> Self {
        Ids { n: 1 } // n1 = first Start block
    }
    /// Never hand out ids at or below `n` (ids used inside preserved XML).
    pub fn reserve(&mut self, n: u32) {
        self.n = self.n.max(n);
    }
    pub fn node(&mut self) -> String {
        self.n += 1;
        format!("n{}", self.n)
    }
    pub fn wire(&mut self) -> String {
        self.n += 1;
        format!("w{}", self.n)
    }
    pub fn case(&mut self) -> String {
        self.n += 1;
        format!("D{}", self.n)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tag {
    Method,
    Wait,
    Paired,
    Start,
}

impl Tag {
    pub fn name(self) -> &'static str {
        match self {
            Tag::Method => "ConfigurableMethodCall",
            Tag::Wait => "ConfigurableWaitFor",
            Tag::Paired => "PairedConfigurableMethodCall",
            Tag::Start => "StartBlock",
        }
    }
}

/// Position of a node in its chain (affects SequenceIn/SequenceOut rendering).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Normal,
    Start,
    LoopIndex,
    Stop,
    Selector,
}

#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub id: String,
    pub tag: Tag,
    pub role: Role,
    pub recipe: &'static Recipe,
    pub values: Vec<Option<String>>,
    pub wired: Vec<bool>,
    pub term_wire: Vec<Option<String>>,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub seq_in: Option<String>,
    pub seq_out: Option<String>,
}

impl Node {
    pub fn new(id: String, tag: Tag, role: Role, target: &str) -> Node {
        let recipe = recipes::recipe(target);
        let n = recipe.terms.len();
        Node {
            id,
            tag,
            role,
            recipe,
            values: recipe
                .terms
                .iter()
                .map(|t| t.default.map(|s| s.to_string()))
                .collect(),
            wired: vec![false; n],
            term_wire: vec![None; n],
            x: 0,
            y: 0,
            width: 0,
            seq_in: None,
            seq_out: None,
        }
    }
    pub fn term_index(&self, term: &str) -> usize {
        self.recipe
            .terms
            .iter()
            .position(|t| t.id == term)
            .unwrap_or_else(|| panic!("{} has no terminal {term}", self.recipe.target))
    }
    pub fn set(&mut self, term: &str, v: impl Into<String>) {
        let i = self.term_index(term);
        self.values[i] = Some(v.into());
    }
    /// Plug index (visible input/output position) per terminal.
    fn plugs(&self) -> Vec<Option<usize>> {
        let mut k = 0;
        self.recipe
            .terms
            .iter()
            .enumerate()
            .map(|(i, t)| {
                if t.plug || (t.special_text && self.wired[i]) {
                    k += 1;
                    Some(k - 1)
                } else {
                    None
                }
            })
            .collect()
    }
    pub fn compute_width(&mut self) {
        let n = self.plugs().iter().filter(|p| p.is_some()).count() as i32;
        self.width = match self.role {
            Role::Start => 70,
            Role::LoopIndex => 47,
            Role::Selector => 85,
            _ if self.recipe.target == "StopNever\\.vix" => 73,
            _ if n == 0 => 75,
            _ => 70 + 31 * n,
        };
    }
    /// x of a terminal's plug (diagram coordinates), used for wire joints.
    fn plug_x(&self, term: &str) -> i32 {
        let i = self.term_index(term);
        match self.plugs()[i] {
            Some(k) if self.role != Role::LoopIndex => self.x + 54 + 31 * k as i32,
            _ => self.x,
        }
    }
    fn render(&self, ind: usize, extra: &str, out: &mut Vec<String>) {
        let p = " ".repeat(ind);
        let tag = self.tag.name();
        out.push(format!(
            "{p}<{tag} Id=\"{}\" Bounds=\"{} {} {} {}\" Target=\"{}\"{extra}>",
            self.id, self.x, self.y, self.width, BLOCK_H, self.recipe.target
        ));
        let plugs = self.plugs();
        for (i, t) in self.recipe.terms.iter().enumerate() {
            let mut val = self.values[i].clone();
            if t.special_text && self.wired[i] {
                val = Some(WIRED_TEXT.to_string());
            }
            let cv = match &val {
                Some(v) => format!(" ConfiguredValue=\"{}\"", esc(v)),
                None => String::new(),
            };
            let wa = match &self.term_wire[i] {
                Some(w) => format!(" Wire=\"{w}\""),
                None => String::new(),
            };
            let bounds = match plugs[i] {
                Some(_) if self.role == Role::LoopIndex => "0 56 30 27".to_string(),
                Some(k) => format!("{} 56 30 27", 54 + 31 * k),
                None => "0 0 0 0".to_string(),
            };
            out.push(format!("{p}    <ConfigurableMethodTerminal{cv}>"));
            out.push(format!(
                "{p}        <Terminal Id=\"{}\" Direction=\"{}\"{wa} DataType=\"{}\" Hotspot=\"0.5 1\" Bounds=\"{bounds}\" />",
                t.id,
                t.dir.xml(),
                t.ty
            ));
            out.push(format!("{p}    </ConfigurableMethodTerminal>"));
        }
        if self.role != Role::Start {
            let wa = self
                .seq_in
                .as_ref()
                .map(|w| format!(" Wire=\"{w}\""))
                .unwrap_or_default();
            let b = if self.role == Role::LoopIndex {
                "0 33 0 0"
            } else {
                "0 33 18 18"
            };
            out.push(format!(
                "{p}    <Terminal Id=\"SequenceIn\" Direction=\"Input\"{wa} DataType=\"{SEQ_TYPE}\" Hotspot=\"0 0.5\" Bounds=\"{b}\" />"
            ));
        }
        if self.recipe.seq_out {
            let wa = self
                .seq_out
                .as_ref()
                .map(|w| format!(" Wire=\"{w}\""))
                .unwrap_or_default();
            let b = match self.role {
                Role::Stop | Role::Selector => "0 0 0 0".to_string(),
                Role::LoopIndex => "29 33 18 18".to_string(),
                Role::Start => "52 33 18 18".to_string(),
                Role::Normal => format!("{} 33 18 18", self.width - 18),
            };
            out.push(format!(
                "{p}    <Terminal Id=\"SequenceOut\" Direction=\"Output\"{wa} DataType=\"{SEQ_TYPE}\" Hotspot=\"1 0.5\" Bounds=\"{b}\" />"
            ));
        }
        out.push(format!("{p}</{tag}>"));
    }
}

/// Reference to a node inside one scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Ref {
    Item(usize),
    Stop,
}

/// A node terminal inside one scope.
pub(crate) type Port = (Ref, &'static str);

#[derive(Clone, Debug)]
pub(crate) struct DataWire {
    pub src: (Ref, &'static str),
    pub dst: (Ref, &'static str),
}

#[derive(Clone, Debug)]
pub(crate) struct LoopItem {
    pub id: String,
    pub interrupt: String,
    pub body: Scope,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub seq_y: i32,
    pub seq_in: Option<String>,
    pub seq_out: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct CaseItem {
    pub id: String,
    pub pattern: String,
    pub body: Scope,
}

#[derive(Clone, Debug)]
pub(crate) struct SwitchItem {
    pub id: String,
    pub selector: Node,
    pub data_type: &'static str,
    pub cases: Vec<CaseItem>,
    pub default: usize,
    pub x: i32,
    pub case_w: i32,
    pub case_h: Vec<i32>,
    pub seq_out: Option<String>,
}

impl SwitchItem {
    fn struct_w(&self) -> i32 {
        self.case_w + 20
    }
    fn height(&self) -> i32 {
        self.case_h.iter().sum::<i32>() + 7 * (self.case_h.len() as i32 - 1).max(0) + 8
    }
    fn top(&self) -> i32 {
        CHAIN_Y + 33 - (self.case_h.first().copied().unwrap_or(BLOCK_H) / 2 + 4)
    }
}

/// Preserved EV3-G XML (an `Unsupported` statement): one block, one loop or one switch
/// (selector + structure).
#[derive(Clone, Debug)]
pub(crate) struct RawItem {
    pub xml: String,
    pub is_switch: bool,
    pub id: String,
    pub id2: String,
    pub w: i32,
    pub h: i32,
    pub x: i32,
    pub y: i32,
    pub has_seq_out: bool,
    pub seq_in: Option<String>,
    pub seq_out: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum Item {
    Block(Node),
    Loop(Box<LoopItem>),
    Switch(Box<SwitchItem>),
    Raw(Box<RawItem>),
}

impl Item {
    fn in_id(&self) -> &str {
        match self {
            Item::Block(n) => &n.id,
            Item::Loop(l) => &l.id,
            Item::Switch(s) => &s.selector.id,
            Item::Raw(r) => &r.id,
        }
    }
    fn out_id(&self) -> &str {
        match self {
            Item::Block(n) => &n.id,
            Item::Loop(l) => &l.id,
            Item::Switch(s) => &s.id,
            Item::Raw(r) => {
                if r.is_switch {
                    &r.id2
                } else {
                    &r.id
                }
            }
        }
    }
    fn has_seq_out(&self) -> bool {
        match self {
            Item::Block(n) => n.recipe.seq_out,
            Item::Raw(r) => r.has_seq_out,
            _ => true,
        }
    }
    fn set_seq_in(&mut self, w: String) {
        match self {
            Item::Block(n) => n.seq_in = Some(w),
            Item::Loop(l) => l.seq_in = Some(w),
            Item::Switch(s) => s.selector.seq_in = Some(w),
            Item::Raw(r) => r.seq_in = Some(w),
        }
    }
    fn set_seq_out(&mut self, w: String) {
        match self {
            Item::Block(n) => n.seq_out = Some(w),
            Item::Loop(l) => l.seq_out = Some(w),
            Item::Switch(s) => s.seq_out = Some(w),
            Item::Raw(r) => r.seq_out = Some(w),
        }
    }
    pub fn width(&self) -> i32 {
        match self {
            Item::Block(n) => n.width,
            Item::Loop(l) => l.w,
            Item::Switch(s) => 85 + s.struct_w(),
            Item::Raw(r) => r.w,
        }
    }
    /// Vertical extent relative to the chain's base y: (top, bottom).
    fn extent(&self) -> (i32, i32) {
        match self {
            Item::Block(_) => (CHAIN_Y, CHAIN_Y + BLOCK_H),
            Item::Loop(l) => {
                let top = CHAIN_Y + 33 - l.seq_y;
                (top, top + l.h)
            }
            Item::Switch(s) => {
                let top = s.top().min(CHAIN_Y);
                (top, (s.top() + s.height()).max(CHAIN_Y + BLOCK_H))
            }
            Item::Raw(r) => (CHAIN_Y, CHAIN_Y + r.h),
        }
    }
    fn height(&self) -> i32 {
        let (t, b) = self.extent();
        b - t
    }
    /// Number of user-visible blocks (loops/switches count 1, built-ins not counted).
    pub fn block_count(&self) -> usize {
        match self {
            Item::Block(_) | Item::Raw(_) => 1,
            Item::Loop(l) => 1 + l.body.block_count(),
            Item::Switch(s) => 1 + s.cases.iter().map(|c| c.body.block_count()).sum::<usize>(),
        }
    }
}

/// One block diagram (root chain of a thread, a loop body or a switch case).
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    pub items: Vec<Item>,
    pub wires: Vec<DataWire>,
    /// Loop scopes: the `LoopIndex` built-in (n0).
    pub index: Option<Node>,
    /// Loop scopes: the stop condition (n1).
    pub stop: Option<Node>,
}

impl Scope {
    pub fn push(&mut self, it: Item) -> usize {
        self.items.push(it);
        self.items.len() - 1
    }
    pub fn node_mut(&mut self, r: Ref) -> &mut Node {
        match r {
            Ref::Item(i) => match &mut self.items[i] {
                Item::Block(n) => n,
                Item::Switch(s) => &mut s.selector,
                _ => panic!("data wire to a structure"),
            },
            Ref::Stop => self.stop.as_mut().expect("stop condition"),
        }
    }
    fn node(&self, r: Ref) -> &Node {
        match r {
            Ref::Item(i) => match &self.items[i] {
                Item::Block(n) => n,
                Item::Switch(s) => &s.selector,
                _ => panic!("data wire to a structure"),
            },
            Ref::Stop => self.stop.as_ref().expect("stop condition"),
        }
    }
    /// Adds a data wire and marks the destination terminal as wired.
    pub fn connect(&mut self, src: (Ref, &'static str), dst: (Ref, &'static str)) {
        let n = self.node_mut(dst.0);
        let i = n.term_index(dst.1);
        n.wired[i] = true;
        self.wires.push(DataWire { src, dst });
    }
    pub fn block_count(&self) -> usize {
        self.items.iter().map(|i| i.block_count()).sum()
    }
    /// Computes node widths and structure sizes (bottom-up).
    pub fn measure(&mut self) {
        if let Some(n) = &mut self.index {
            n.compute_width();
        }
        if let Some(n) = &mut self.stop {
            n.compute_width();
        }
        for it in &mut self.items {
            match it {
                Item::Block(n) => n.compute_width(),
                Item::Loop(l) => {
                    l.body.measure();
                    let body_w: i32 = l.body.items.iter().map(|i| i.width()).sum();
                    let stop_w = l.body.stop.as_ref().map(|n| n.width).unwrap_or(73);
                    l.w = 47 + body_w + stop_w + 34;
                    let inner = l
                        .body
                        .items
                        .iter()
                        .map(|i| i.height())
                        .max()
                        .unwrap_or(BLOCK_H)
                        .max(BLOCK_H);
                    l.h = inner + 2 * CHAIN_Y + 4;
                    l.seq_y = CHAIN_Y + 43;
                }
                Item::Switch(s) => {
                    s.selector.compute_width();
                    let mut ws = vec![];
                    let mut hs = vec![];
                    for c in &mut s.cases {
                        c.body.measure();
                        ws.push(36 + c.body.items.iter().map(|i| i.width()).sum::<i32>());
                        hs.push(
                            c.body
                                .items
                                .iter()
                                .map(|i| i.height())
                                .max()
                                .unwrap_or(BLOCK_H)
                                .max(BLOCK_H)
                                + 2 * CHAIN_Y,
                        );
                    }
                    s.case_w = ws.into_iter().max().unwrap_or(0).max(203);
                    s.case_h = hs;
                }
                Item::Raw(_) => {}
            }
        }
    }
    /// Height of the chain (for stacking several Start blocks).
    pub fn extent(&self) -> (i32, i32) {
        let mut top = CHAIN_Y;
        let mut bot = CHAIN_Y + BLOCK_H;
        for it in &self.items {
            let (t, b) = it.extent();
            top = top.min(t);
            bot = bot.max(b);
        }
        (top, bot)
    }

    /// Places the chain left to right starting at `start_x`, chain base at `base_y`.
    fn layout(&mut self, start_x: i32, base_y: i32) {
        let mut x = start_x;
        for it in &mut self.items {
            let w = it.width();
            match it {
                Item::Block(n) => {
                    n.x = x;
                    n.y = base_y + CHAIN_Y;
                }
                Item::Loop(l) => {
                    l.x = x;
                    l.y = base_y + CHAIN_Y + 33 - l.seq_y;
                }
                Item::Switch(s) => {
                    s.x = x;
                    s.selector.x = x;
                    s.selector.y = base_y + CHAIN_Y;
                }
                Item::Raw(r) => {
                    r.x = x;
                    r.y = base_y + CHAIN_Y;
                }
            }
            x += w;
        }
        if let Some(n) = &mut self.index {
            n.x = 0;
            n.y = base_y + CHAIN_Y;
        }
        if let Some(n) = &mut self.stop {
            n.x = x;
            n.y = base_y + CHAIN_Y;
        }
    }

    /// Assigns sequence and data wire ids; returns (first wire, tail wire, wire lines).
    /// `first` is the joint of the chain start (`n1:SequenceOut`), `last` the joint of the
    /// chain end (`n1:SequenceIn`) if the chain must end somewhere.
    fn wire(
        &mut self,
        first: &str,
        last: Option<&str>,
        ids: &mut Ids,
        ind: usize,
    ) -> (Option<String>, Option<String>, Vec<String>) {
        let p = " ".repeat(ind);
        let mut lines = vec![];
        let mut first_wire = None;
        let mut prev: Option<(Option<usize>, String)> = Some((None, first.to_string()));
        for i in 0..self.items.len() {
            let Some((prev_idx, prev_joint)) = prev.take() else {
                break; // chain ended at a block without SequenceOut (Stop Program)
            };
            let w = ids.wire();
            lines.push(format!(
                "{p}<Wire Id=\"{w}\" Joints=\"N({prev_joint}) N({}:SequenceIn)\" />",
                self.items[i].in_id()
            ));
            self.items[i].set_seq_in(w.clone());
            match prev_idx {
                Some(j) => self.items[j].set_seq_out(w),
                None => first_wire = Some(w),
            }
            if self.items[i].has_seq_out() {
                prev = Some((Some(i), format!("{}:SequenceOut", self.items[i].out_id())));
            }
        }
        let mut tail = None;
        if let (Some(last), Some((prev_idx, prev_joint))) = (last, prev) {
            let w = ids.wire();
            lines.push(format!(
                "{p}<Wire Id=\"{w}\" Joints=\"N({prev_joint}) N({last})\" />"
            ));
            match prev_idx {
                Some(j) => self.items[j].set_seq_out(w.clone()),
                None => first_wire = Some(w.clone()),
            }
            tail = Some(w);
        }
        // data wires, grouped by source (fan-out uses B(0) branches)
        let mut groups: Vec<(Port, Vec<Port>)> = vec![];
        for dw in &self.wires {
            match groups.iter_mut().find(|g| g.0 == dw.src) {
                Some(g) => g.1.push(dw.dst),
                None => groups.push((dw.src, vec![dw.dst])),
            }
        }
        for (k, (src, dsts)) in groups.into_iter().enumerate() {
            let w = ids.wire();
            let (sid, sx) = {
                let n = self.node(src.0);
                (n.id.clone(), n.plug_x(src.1))
            };
            {
                let n = self.node_mut(src.0);
                let i = n.term_index(src.1);
                n.term_wire[i] = Some(w.clone());
            }
            let mut parts = vec![];
            for (j, dst) in dsts.iter().enumerate() {
                let (did, dx) = {
                    let n = self.node(dst.0);
                    (n.id.clone(), n.plug_x(dst.1))
                };
                {
                    let n = self.node_mut(dst.0);
                    let i = n.term_index(dst.1);
                    n.term_wire[i] = Some(w.clone());
                }
                let vy = 22 + 6 * (k as i32 % 3) + 8 * j as i32;
                if j == 0 {
                    parts.push(format!(
                        "N({sid}:{}) v({vy}) h({}) N({did}:{})",
                        src.1,
                        dx - sx,
                        dst.1
                    ));
                } else {
                    parts.push(format!("B(0) v({vy}) h({}) N({did}:{})", dx - sx, dst.1));
                }
            }
            lines.push(format!(
                "{p}<Wire Id=\"{w}\" Joints=\"{}\" />",
                parts.join(" ")
            ));
        }
        (first_wire, tail, lines)
    }

    fn render_items(&mut self, ind: usize, ids: &mut Ids, out: &mut Vec<String>) {
        for it in &mut self.items {
            match it {
                Item::Block(n) => n.render(ind, "", out),
                Item::Loop(l) => render_loop(l, ind, ids, out),
                Item::Switch(s) => render_switch(s, ind, ids, out),
                Item::Raw(r) => render_raw(r, ind, out),
            }
        }
    }
}

fn render_loop(l: &mut LoopItem, ind: usize, ids: &mut Ids, out: &mut Vec<String>) {
    let p = " ".repeat(ind);
    l.body.layout(47, 0);
    let index_id = l
        .body
        .index
        .as_ref()
        .map(|n| n.id.clone())
        .unwrap_or_else(|| "n0".into());
    let stop_id = l
        .body
        .stop
        .as_ref()
        .map(|n| n.id.clone())
        .unwrap_or_else(|| "n1".into());
    let (first, tail, wires) = l.body.wire(
        &format!("{index_id}:SequenceOut"),
        Some(&format!("{stop_id}:SequenceIn")),
        ids,
        ind + 4,
    );
    if let Some(n) = &mut l.body.index {
        n.seq_out = first;
    }
    if let Some(n) = &mut l.body.stop {
        n.seq_in = tail;
    }
    out.push(format!(
        "{p}<ConfigurableWhileLoop Id=\"{}\" Bounds=\"{} {} {} {}\" DiagramId=\"d0\" InterruptName=\"{}\">",
        l.id, l.x, l.y, l.w, l.h, l.interrupt
    ));
    let wa = |w: &Option<String>| {
        w.as_ref()
            .map(|w| format!(" Wire=\"{w}\""))
            .unwrap_or_default()
    };
    out.push(format!(
        "{p}    <Terminal Id=\"SequenceIn\" Direction=\"Input\"{} DataType=\"{SEQ_TYPE}\" Hotspot=\"0 0.5\" Bounds=\"0 {} 18 18\" />",
        wa(&l.seq_in),
        l.seq_y
    ));
    out.push(format!(
        "{p}    <Terminal Id=\"SequenceOut\" Direction=\"Output\"{} DataType=\"{SEQ_TYPE}\" Hotspot=\"1 0.5\" Bounds=\"{} {} 18 18\" />",
        wa(&l.seq_out),
        l.w - 18,
        l.seq_y
    ));
    out.push(format!(
        "{p}    <ConfigurableWhileLoop.BuiltInMethod CallType=\"LoopIndex\">"
    ));
    if let Some(n) = &l.body.index {
        n.render(ind + 8, "", out);
    }
    out.push(format!("{p}    </ConfigurableWhileLoop.BuiltInMethod>"));
    out.push(format!(
        "{p}    <ConfigurableWhileLoop.BuiltInMethod CallType=\"StopCondition\">"
    ));
    if let Some(n) = &l.body.stop {
        n.render(ind + 8, "", out);
    }
    out.push(format!("{p}    </ConfigurableWhileLoop.BuiltInMethod>"));
    l.body.render_items(ind + 4, ids, out);
    out.extend(wires);
    out.push(format!("{p}</ConfigurableWhileLoop>"));
}

fn render_switch(s: &mut SwitchItem, ind: usize, ids: &mut Ids, out: &mut Vec<String>) {
    let p = " ".repeat(ind);
    let extra = format!(" PairedStructure=\"{}\"", s.id);
    s.selector.render(ind, &extra, out);
    let sx = s.x + 85;
    let sy = s.selector.y - CHAIN_Y + s.top();
    let struct_w = s.struct_w();
    let h0 = s.case_h.first().copied().unwrap_or(BLOCK_H);
    let default_id = s
        .cases
        .get(s.default)
        .map(|c| c.id.clone())
        .unwrap_or_default();
    out.push(format!(
        "{p}<ConfigurableFlatCaseStructure Id=\"{}\" Bounds=\"{sx} {sy} {struct_w} {}\" DataType=\"{}\" UserSelectorBounds=\"0 0 0 0\" Default=\"{default_id}\" PairedConfigurableMethodCall=\"{}\">",
        s.id,
        s.height(),
        s.data_type,
        s.selector.id
    ));
    let wa = s
        .seq_out
        .as_ref()
        .map(|w| format!(" Wire=\"{w}\""))
        .unwrap_or_default();
    out.push(format!(
        "{p}    <Terminal Id=\"SequenceOut\" Direction=\"Output\"{wa} DataType=\"{SEQ_TYPE}\" Hotspot=\"1 0.5\" Bounds=\"{} {} 18 18\" />",
        struct_w - 18,
        h0 / 2 + 4
    ));
    let mut cy = 4;
    let case_w = s.case_w;
    for (c, ch) in s.cases.iter_mut().zip(s.case_h.clone()) {
        c.body.layout(18, 0);
        let (first, tail, wires) = c.body.wire(
            "Output:SequenceTerminal",
            Some("Input:SequenceTerminal"),
            ids,
            ind + 8,
        );
        out.push(format!(
            "{p}    <ConfigurableFlatCaseStructure.Case Id=\"{}\" Bounds=\"10 {cy} {case_w} {ch}\" Pattern=\"{}\">",
            c.id,
            esc(&c.pattern)
        ));
        let fw = first.map(|w| format!(" Wire=\"{w}\"")).unwrap_or_default();
        let tw = tail.map(|w| format!(" Wire=\"{w}\"")).unwrap_or_default();
        out.push(format!(
            "{p}        <SequenceNode Id=\"Output\" Bounds=\"0 {} 18 18\">",
            CHAIN_Y + 33
        ));
        out.push(format!(
            "{p}            <Terminal Id=\"SequenceTerminal\" Direction=\"Output\"{fw} DataType=\"{SEQ_TYPE}\" Hotspot=\"1 0.5\" Bounds=\"0 0 18 18\" />"
        ));
        out.push(format!("{p}        </SequenceNode>"));
        out.push(format!(
            "{p}        <SequenceNode Id=\"Input\" Bounds=\"{} {} 18 18\">",
            case_w - 19,
            CHAIN_Y + 33
        ));
        out.push(format!(
            "{p}            <Terminal Id=\"SequenceTerminal\" Direction=\"Input\"{tw} DataType=\"{SEQ_TYPE}\" Hotspot=\"0 0.5\" Bounds=\"0 0 18 18\" />"
        ));
        out.push(format!("{p}        </SequenceNode>"));
        c.body.render_items(ind + 8, ids, out);
        out.extend(wires);
        out.push(format!("{p}    </ConfigurableFlatCaseStructure.Case>"));
        cy += ch + 7;
    }
    out.push(format!("{p}</ConfigurableFlatCaseStructure>"));
}

fn render_raw(r: &RawItem, ind: usize, out: &mut Vec<String>) {
    let text = crate::xmlw::rewrite_raw(r);
    let p = " ".repeat(ind);
    for line in text.replace("\r\n", "\n").lines() {
        out.push(format!("{p}{}", line.trim_start()));
    }
}

/// One thread: a Start block and its chain.
pub(crate) struct Thread {
    pub start: Node,
    pub chain: Scope,
}

/// Renders all threads into the lines of `__RootDiagram__` (stacked vertically).
pub(crate) fn render_root(threads: &mut [Thread], ids: &mut Ids) -> Vec<String> {
    let ind = 16;
    let mut out = vec![];
    let mut base_y = 0;
    let mut wires_all = vec![];
    for (k, t) in threads.iter_mut().enumerate() {
        t.chain.measure();
        t.start.compute_width();
        let (top, bot) = t.chain.extent();
        if k > 0 {
            base_y += 40 - top;
        }
        t.start.x = 42;
        t.start.y = base_y + CHAIN_Y;
        t.chain.layout(112, base_y);
        let (first, _, wires) =
            t.chain
                .wire(&format!("{}:SequenceOut", t.start.id), None, ids, ind);
        t.start.seq_out = first;
        t.start.render(ind, "", &mut out);
        t.chain.render_items(ind, ids, &mut out);
        wires_all.push(wires);
        out.extend(wires_all.pop().unwrap_or_default());
        base_y += bot;
    }
    out
}
