//! IR <-> Blockly workspace JSON, block catalog (categories, colours, zh-Hant/en labels) and
//! helpers the GUI needs (span -> block lookup, port inference).
//!
//! CONTRACT (docs/STAGE_B_CONTRACTS.md): the signatures below are used by `ev3-wasm`; keep them.
//!
//! * One block type per IR construct (see [`catalog`]); literals in inputs are shadow blocks.
//! * Blockly ids are `"b<IR id>"`; [`program_to_blocks_mapped`] also returns IR id -> Blockly id
//!   (some IR nodes have no block of their own, e.g. `x = x + 1` is one "change x by 1" block).
//! * Round trip: `blocks_to_program(program_to_blocks(p)).program.normalized() == p.normalized()`.

mod catalog;
mod from_blocks;
mod layout;
mod query;
mod to_blocks;

#[cfg(test)]
mod tests;

pub use catalog::block_diag_message;
pub use query::{infer_ports, node_at_span};
pub use to_blocks::program_to_blocks_mapped;

use ev3_ir::Program;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Positions of top-level stacks, keyed `"vars"`, `"main"`, `"thread:<n>"` (n = index in
/// `Program::threads`, 1..), `"def:<name>"`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    #[serde(default)]
    pub stacks: BTreeMap<String, Pos>,
    /// Stacks shown collapsed to one line (same keys as `stacks`). Only whole stacks can be
    /// collapsed: their keys survive edits, the place of an inner block does not.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub collapsed: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pos {
    pub x: f64,
    pub y: f64,
}

/// What the GUI shows in the block editor: Blockly's JSON serialization plus program-level data
/// that has no block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlocksDoc {
    pub name: String,
    #[serde(default)]
    pub trailing_comments: Vec<String>,
    /// `Blockly.serialization.workspaces.save()` format: `{"blocks": {"languageVersion": 0, "blocks": [...]}}`.
    ///
    /// Deserialised without serde_json's recursion limit: Blockly nests one JSON level per
    /// chained statement, so `serde_json::from_str::<BlocksDoc>` would otherwise fail for longer
    /// programs (the limit is 128 levels).
    #[serde(deserialize_with = "deep_value")]
    pub workspace: serde_json::Value,
}

fn deep_value<'de, D: Deserializer<'de>>(d: D) -> Result<serde_json::Value, D::Error> {
    use serde::de::Error;
    // RawValue capture is iterative in serde_json (no depth limit); the raw text is then parsed
    // with the limit disabled.
    let raw: Box<serde_json::value::RawValue> = Deserialize::deserialize(d)?;
    let mut de = serde_json::Deserializer::from_str(raw.get());
    de.disable_recursion_limit();
    let v = serde_json::Value::deserialize(&mut de).map_err(D::Error::custom)?;
    de.end().map_err(D::Error::custom)?;
    Ok(v)
}

/// Problem found while reading blocks (e.g. an empty input), attached to a Blockly block id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlockDiag {
    pub block_id: String,
    /// "error" | "warning"
    pub severity: String,
    /// i18n key (catalog `messages`), e.g. `blocks.empty_input`.
    pub key: String,
    pub args: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FromBlocks {
    /// Program with ids renumbered in pre-order (`Program::renumber`), spans zero.
    pub program: Program,
    /// IR id -> Blockly block id of the block that produced that node.
    pub id_map: Vec<(u32, String)>,
    pub diagnostics: Vec<BlockDiag>,
    /// Positions of the top-level stacks found in the workspace.
    pub layout: Layout,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MotorDevice {
    #[default]
    None,
    Large,
    Medium,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SensorDevice {
    #[default]
    None,
    Touch,
    Color,
    Ultrasonic,
    Gyro,
    Infrared,
}

/// Devices on the brick ports: motors A..D, sensors 1..4.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ports {
    pub motors: [MotorDevice; 4],
    pub sensors: [SensorDevice; 4],
}

/// The block catalog for the frontend (both languages): `styles`, `categories` (with toolbox
/// contents), Blockly JSON `blocks` definitions (labels as `%{BKY_KEY}`), `templates` (toolbox
/// item with default shadows for every block type), `ports` (port fields per block type) and
/// `messages` (`zh-Hant` / `en`).
pub fn catalog() -> serde_json::Value {
    catalog::catalog()
}

/// IR -> block workspace. Blockly ids are derived from IR ids (`"b<id>"`).
pub fn program_to_blocks(p: &Program, layout: Option<&Layout>) -> BlocksDoc {
    program_to_blocks_mapped(p, layout).0
}

/// Block workspace -> IR.
pub fn blocks_to_program(doc: &BlocksDoc) -> FromBlocks {
    from_blocks::blocks_to_program(doc)
}

/// IR id -> Blockly id for the workspace `program_to_blocks(p, _)` produces. Use it instead of
/// `"b<id>"` to put diagnostics on blocks: a few IR nodes are drawn as part of another block
/// (`x = x + e` is one "change" block).
pub fn block_ids(p: &Program) -> Vec<(u32, String)> {
    program_to_blocks_mapped(p, None).1
}
