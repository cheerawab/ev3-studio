# ev3-blocks – block catalog and IR <-> Blockly JSON

Used by the GUI (through `ev3-wasm`). Pure Rust, no Blockly at runtime.

* `catalog()` – everything the frontend needs to register the blocks: 72 block types as Blockly
  JSON definitions (labels/tooltips as `%{BKY_KEY}` references), block styles (colours), the 8
  toolbox categories (動作 感測 控制 運算 變數 螢幕 聲音 我的積木) with their contents, a default
  "template" per block type (with default shadow inputs), port roles per block type (for the
  port panel defaults) and the zh-Hant / English message table (labels, hover help, dropdown
  texts, block diagnostics).
* `program_to_blocks(&Program, Option<&Layout>) -> BlocksDoc` / `program_to_blocks_mapped` (also
  returns IR id -> Blockly id) – Blockly ids are `b<IR id>`; literals in inputs are shadow blocks;
  stacks without a stored position are placed by `layout.rs` (estimated block sizes).
* `blocks_to_program(&BlocksDoc) -> FromBlocks { program, id_map, diagnostics, layout }` – reads
  a Blockly workspace (`Blockly.serialization.workspaces.save` format); problems (empty inputs,
  loose blocks, bad names, bad list/parameter text…) become `BlockDiag`s on Blockly ids.
* `node_at_span`, `infer_ports`, `block_diag_message`.

## Block design
* One block type per IR construct; every statement block has previous and next connections (the
  IR allows statements after `forever`/`stop`/`break`).
* Hats: `ev3_main` (當程式開始 = threads[0]), `ev3_thread` (同時執行), `ev3_def` (定義積木 name +
  parameter text `a, b: text, c: bool`), `ev3_vars` (the variables stack with one declaration
  block per variable: number / text / true-false / number list with its start value).
* Variables are referenced by NAME (`field_ev3_var`, a frontend field), not with Blockly's
  variable model; parameters use the same "variable" block.
* `x = x + e` is shown as the Scratch-like "把 x 增加 e" block (round-trips exactly).
* Comments: comment statement block; comments of declarations / blocks / threads = Blockly's
  block comment icon; `Program.name` and trailing comments live in `BlocksDoc`.
* Imported EV3-G blocks we cannot model: `ev3_unsupported` keeping target + XML in extraState.
* Connection checks: conditions accept `Boolean`; number inputs `Number`. The frontend loads
  text-derived programs with a permissive checker so type errors still load (and get a badge).

## Tests (`cargo test -p ev3-blocks`, 18)
Round trips `blocks_to_program(program_to_blocks(p)) == p` (normalized) for the four examples and
a program with every IR construct (comments everywhere, elif chains, statements after forever,
negative numbers, unary minus, escaped text, unsupported block, parameters, arrays); BlocksDoc
JSON round trip incl. documents deeper than serde_json's recursion limit; layouts; diagnostics
of broken workspaces; `node_at_span`; `infer_ports`; catalog completeness (every produced block
type defined, every message key in both languages, well-formed `%n` placeholders).
