# ev3-wasm – the core for the web UI

`wasm-bindgen` bindings used by `app/src/lib/core.ts` (browser and Tauri webview). Build:
`cd app && npm run wasm` (`wasm-pack build --release --target web`, output `app/src/wasm/pkg`,
gitignored; wasm-opt is off so no extra download is needed).

* `src/api.rs` – plain Rust API (tested with `cargo test -p ev3-wasm`): `check`, `format`,
  `text_to_blocks`, `blocks_to_text`, `compile`, `export_ev3`, `import_ev3`, `infer_ports`,
  simulator config. Diagnostics are rendered in zh-Hant or English and carry the IR node id
  (`node_at_span`) and, where known, the Blockly block id.
* `src/lib.rs` – thin bindings: JSON strings for structured results, `Uint8Array` for `.rbf` /
  `.ev3` bytes, and the `Sim` class (one `ev3_vm::Vm`: `run_until`, LCD bytes, buttons, sensors,
  motor hand positions, motor states, LED, sound events).
