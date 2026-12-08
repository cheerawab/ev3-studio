# EV3 Studio – architecture

```
           text (.ev3s)                    EV3-G project (.ev3)
               │  ev3-lang (parse/print)        │  ev3-ev3g (import/export)
               ▼                                ▼
            ┌──────────────── ev3-ir::Program ────────────────┐   ← block editor (Stage B GUI)
            └───────────────────────┬─────────────────────────┘
                                    │ ev3-compiler
                                    ▼
                        ev3-bytecode::Image  ──► .rbf bytes ──► ev3-link (USB/WiFi/BT upload, SD folder)
                                    │                    └────► ev3-vm (simulator executes the SAME bytes)
                                    ▼
                         disassembler / .lms golden tests
```

## Crates

| crate | role | depends on |
|---|---|---|
| `ev3-glyphs` | 11×11 pixel glyphs for non-ASCII screen text (table converted from the OFL font Cubic 11 by `tools/glyph_font/build.py`), glyph → rectangles | – |
| `ev3-ir` | program model (`Program`, `Stmt`, `Expr`, `SensorRead` ...), type checker, diagnostics with i18n keys, zh-Hant/en message table | serde |
| `ev3-lang` | text language: lexer, parser (IR + spans + ids), printer (canonical formatting) | ev3-ir |
| `ev3-bytecode` | opcode tables (generated from the firmware headers by `tools/gen_optable.py`), parameter encoder, `Code` builder with labels, `.rbf` image writer/parser, disassembler, `.lms` assembler (byte-identical to LEGO's `assembler.jar`) | serde |
| `ev3-compiler` | IR → `Image` (+ symbol table of globals for tests/GUI watch) | ev3-ir, ev3-bytecode |
| `ev3-vm` | brick simulator executing `.rbf` | ev3-bytecode |
| `ev3-ev3g` | IR → `.ev3` zip (EV3-G 1.4.5), `.ev3` → IR, structural validator (port of check.py) | ev3-ir, zip, roxmltree |
| `ev3-link` | system/direct commands, USB HID / WiFi / serial transports, mock brick, SD-folder save | (hidapi optional) |
| `ev3s` | CLI: `check fmt build run-sim export-ev3 import-ev3 disasm upload` | all |
| `ev3-blocks` | block catalog (72 block types, categories, colours, zh-Hant/en labels and hover help), IR ⇄ Blockly workspace JSON, span → node lookup, port inference (crates/ev3-blocks/README.md) | ev3-ir, serde_json |
| `ev3-wasm` | WASM core of the GUI (wasm-bindgen): check / fmt / text⇄blocks / compile / simulate / export-ev3 / import-ev3 (crates/ev3-wasm/README.md) | all core crates |
| `ev3-replay` | Plays a recorded round of a program again in `ev3-vm` and returns a film (LCD, light, tones); WebAssembly for the replay page in `site/` | `ev3-vm` |
| `app/src-tauri` (`ev3-studio-app`) | Tauri 2 desktop shell: native dialogs, files + sidecar, SD-card folder, brick fonts, brick connection (USB/WiFi/serial, mock brick with `EV3_STUDIO_MOCK_BRICK=1`) | tauri, ev3-link (usb), ev3-vm |

No global state anywhere; all public data types are `serde` types so the Tauri GUI can pass
them to the web UI.

## IR (ev3-ir)

* `Program { name, vars: Vec<VarDecl>, functions: Vec<Function>, threads: Vec<Thread>, trailing_comments }`
* `threads[0]` = main thread (top-level statements of the text); further threads = `thread:` blocks
  (extra EV3-G Start blocks). All threads start at program start.
* Variables are global, typed by their literal initial value (`number`, `bool`, `text`,
  `array` of numbers). Initial values are set before any thread runs.
* Functions = "My Blocks": typed input parameters, no return value (Scratch-like). Not
  re-entrant (lms2012 SUBCALLs are not): recursion is a check error; two threads calling the
  same block serialise (firmware CALL blocks until the subcall is free).
* Every `Stmt`/`Expr`/`VarDecl`/`Function`/`Thread` has `id: BlockId` and `span: Span`.
  `Program::renumber()` assigns ids in pre-order; the parser calls it, the GUI keeps ids stable
  and allocates new ones above `Program::max_id()`. `Program::normalized()` (ids renumbered,
  spans stripped) is the equality used by round-trip tests.
* `StmtKind::Unsupported { target, xml }` keeps EV3-G blocks we cannot model (export writes the
  XML back; the compiler skips them with a warning).

## Bytecode conventions used by the compiler (contract with ev3-vm)

* Numbers are `DATAF` (EV3-G uses Single everywhere). Booleans are `DATA8` 0/1. Text is a
  `DATAS` buffer of `TEXT_SIZE` = 64 bytes. Number arrays are `HANDLE` globals created with
  `ARRAY(CREATEF, n, handle)`.
* Globals: user variables + per-timer start times (`DATA32`, µs from `TIMER_READ_US`).
  Locals: expression temporaries of each object.
* Objects: object 1 = MAIN `vmthread` (initialises globals and timers, starts the other
  threads with `OBJECT_START`, then runs the main body); one `vmthread` per extra thread; one
  `subcall` per user block.
* Opcodes emitted (the VM must implement at least these, exactly as the firmware does):
  `JR JR_FALSE JR_TRUE OBJECT_END OBJECT_START CALL RETURN PROGRAM_STOP NOP`,
  `MOVE8_8 MOVE8_F MOVEF_8 MOVEF_F MOVEF_32 MOVE32_F MOVE32_32 MOVE16_F MOVEF_16`,
  `ADDF SUBF MULF DIVF ADD32 SUB32 SUB16 MUL8 MOVE16_8 WRITE8 MATH(EXP MOD FLOOR CEIL ROUND ABS NEGATE SQRT LOG LN SIN COS TAN ASIN ACOS ATAN POW TRUNC)`,
  `CP_LTF CP_GTF CP_EQF CP_NEQF CP_LTEQF CP_GTEQF CP_EQ8 CP_NEQ8`, `AND8 OR8 XOR8`,
  `RANDOM`, `STRINGS(DUPLICATE ADD COMPARE VALUE_TO_STRING GET_SIZE)`,
  `ARRAY(CREATEF RESIZE SIZE FILL DELETE) ARRAY_READ ARRAY_WRITE`,
  `TIMER_WAIT TIMER_READY TIMER_READ_US`,
  `UI_DRAW(UPDATE CLEAN TEXT LINE RECT FILLRECT CIRCLE FILLCIRCLE PIXEL SELECT_FONT)`,
  `UI_BUTTON(PRESSED)`, `UI_WRITE(LED)`, `SOUND(TONE BREAK) SOUND_READY`,
  `OUTPUT_SPEED OUTPUT_POWER OUTPUT_START OUTPUT_STOP OUTPUT_STEP_SPEED OUTPUT_TIME_SPEED
   OUTPUT_STEP_SYNC OUTPUT_TIME_SYNC OUTPUT_READY OUTPUT_CLR_COUNT OUTPUT_GET_COUNT OUTPUT_READ OUTPUT_RESET`,
  `INPUT_DEVICE(READY_SI)` (type 0 = keep, mode = the reading's mode).
* Text safety: the firmware's `STRINGS ADD`/`DUPLICATE` are unbounded (`sprintf`/`strcpy`).
  All text values are kept <= 63 bytes: literals are checked (`check.text_too_long`), numbers are
  converted with at most 20 characters, and before `ADD` the right part is cut with `WRITE8(0, 63 -
  GET_SIZE(left), copy)`.
* String constants use `LCS` (0x84). The `.lms` assembler can emit 0x80 like LEGO's (golden tests).

## Display rule (no flicker)

The brick pushes the LCD at most every 100 ms with the latest UPDATEd buffer (VERIFIED.md).
EV3-G emits `UPDATE` after every Display block, so clear-then-redraw flickers. Our compiler
emits `UI_DRAW(UPDATE)` once per *user-visible step*: it tracks at compile time whether the
screen may have been drawn since the last update ("dirty"), and emits UPDATE only at

1. the end of every loop iteration (before jumping back),
2. before every statement that waits or blocks (`wait`, `wait until`, motor `on_for_*`,
   `sound.tone(..., wait=True)`),
3. the end of a thread,

and only when the screen is dirty at that point (a call to a user block that draws makes the
caller dirty; user blocks themselves do not update at their end). `screen.update()` forces one.

## VM (ev3-vm)

Executes `.rbf` bytes with firmware semantics (`reference/lms2012`): objects, scheduling
(`PRG_PRIORITY` instructions or a blocking opcode per slice, round-robin), locals/globals,
handles, the opcodes above. Deterministic: virtual clock advanced by a cost model
(`instructions_per_second`, default is an ESTIMATE, configurable); when all threads wait, time
jumps to the next wake-up. Host API injects sensors/buttons/motor positions and reads the LCD
(displayed buffer after the 10 fps push, plus the draw buffer), text-draw log, sound events,
motor state, LED, globals.

## EV3-G (ev3-ev3g)

Export without Activity files (VERIFIED.md). Block XML recipes are copied from real samples
(see reference/py-generator/skill-references/generated-block-xml.md). Expressions become Math
(Advanced) blocks with up to 4 wired inputs; variables are read once per scope and fanned out.
Every exported program is run through the validator (port of check.py) in tests.

## Tests

* unit tests in every crate; `crates/ev3-bytecode/tests/golden.rs` (byte-identical to LEGO's
  `assembler.jar`: our `tests/golden/*.lms` and, when `reference/` + Java exist, the five firmware
  apps); `crates/ev3-compiler/tests/vm_semantics.rs` (compiled programs executed in ev3-vm);
  `crates/ev3-ev3g` tests (validator on every export, real EV3-G samples, round trips);
  `crates/ev3s/tests/examples.rs` (the examples end to end) and `cli.rs` (the binary).
* `tools/export_ev3g_check.sh` writes `out/ev3g-check/*.ev3` + probes and `out/brick/*.rbf` for
  checks on real EV3-G / a real brick.

Firmware notes that shaped the code: `UI_DRAW(UPDATE)` resets the font to NORMAL (cUiUpdateLcd), so
the compiler emits `SELECT_FONT` before every `TEXT`; `ARRAY_READ` out of range ends the program;
unconnected sensor ports read NaN (a touch test `NaN > 0.5` is false).

# Stage B: the GUI (`app/`)

```
 app/ (Svelte 5 + TypeScript + Vite, port 5178)                       app/src-tauri (Tauri 2, desktop only)
 ┌───────────────────────────────────────────────────────────┐        ┌─────────────────────────────────┐
 │ Toolbar · Blocks (Blockly zelos) | Text (CodeMirror 6)     │        │ commands: open/save dialogs,     │
 │ Diagnostics · Simulator (LCD canvas, buttons, LED)         │ invoke │ SD-card folder, font files,      │
 │ Port panel (motor dials, sensor controls)                  │◄──────►│ brick scan/connect/download/run  │
 │            │ lib/doc.svelte.ts (sync + undo history)       │        │ (ev3-link: USB HID/WiFi/serial)  │
 │            ▼                                                │        └─────────────────────────────────┘
 │ lib/core.ts ──► WASM: crates/ev3-wasm (wasm-bindgen)        │
 │                  ├ ev3-lang (parse/check/format)            │
 │                  ├ ev3-blocks (IR <-> Blockly JSON, catalog)│
 │                  ├ ev3-compiler (.rbf)  ├ ev3-ev3g (.ev3)   │
 │                  └ ev3-vm (simulator, real time via rAF)    │
 └───────────────────────────────────────────────────────────┘
```

* **One core for both targets.** The browser build and the Tauri webview run the same frontend and
  the same WASM core (`crates/ev3-wasm`, built by `npm run wasm` with `wasm-pack --target web`).
  Tauri adds only native I/O (`app/src/lib/platform/tauri.ts` ⇄ `app/src-tauri`); the browser
  implementation (`platform/browser.ts`) uses file inputs/downloads and the File System Access
  API where available. Brick buttons show "需要桌面版" in the browser.
* **Simulator** = `ev3-vm` in WASM on the UI thread: every animation frame runs the VM up to the
  wall-clock time (advance clamped per frame, paused in hidden tabs); the LCD canvas is redrawn
  only when the VM pushed a new frame (≤ 10 fps, brick behaviour), nearest-neighbour scaled.
  (Decision: WASM also in Tauri instead of a Rust thread – one code path, no IPC per frame.)
  "Reset state" (`SimController.resetState` → `Vm::reset_devices`) puts motors, sensors, brick
  buttons and the status light back to their start state without touching the running program.
* **Source of truth = the text** (`app.source`, canonical `.ev3s`). Block edits →
  `ev3_blocks::blocks_to_program` → `ev3_lang::print` → text. Text edits → parse; the block
  workspace is rebuilt from the IR (`program_to_blocks`) when it becomes visible (mode switch,
  split view after a pause) and the text parses. Blockly ids are `b<IR id>` after a rebuild;
  `blocks_to_text` returns the IR-id → Blockly-id map.
* **Diagnostics on blocks**: the text is checked (spans), `ev3_blocks::node_at_span` finds the IR
  node (pre-order id), the id map gives the Blockly block, which gets a red badge. Block-level
  problems (empty inputs, loose blocks) come from `blocks_to_program` with Blockly ids.
* **Undo/redo** across blocks and text: one history of text snapshots (+ layout)
  (`app/src/lib/history.ts`); block edits commit immediately, typing after an 0.8 s pause.
  Blockly's and CodeMirror's own undo stacks are not used.
* **Files**: `name.ev3s` (canonical text, formatted on save) + optional sidecar
  `name.ev3s.layout.json` `{version: 1, ports, layout: {stacks: {"main"|"vars"|"thread:<n>"|"def:<name>": {x, y}}}}`.
  In the browser the sidecar is kept in localStorage under the file name. Opening `.ev3` imports it
  (`ev3_ev3g::import_ev3`). The current work is autosaved to localStorage.
* **Ports**: the port panel edits `app.ports` (motors A–D, sensors 1–4); toolbox blocks default to
  those ports; the simulator attaches the matching devices. Opening a file without a sidecar infers
  the ports from the program (`ev3_blocks::infer_ports`).
* **i18n**: `app/src/lib/i18n/{core,blocks,sim,desktop}.ts` (zh-Hant first, English); block labels
  and tooltips come from the Rust catalog; diagnostics are rendered by the Rust i18n table.
* **Incremental block updates** (`app/src/lib/blockly/patch.ts`): a text → blocks sync compares
  the current workspace with the new document by structural hashes (ids ignored), keeps equal
  subtrees, patches fields/literals in place and replaces only the changed part of a statement
  chain (common prefix/suffix). Fishing (405 blocks): full rebuild ≈ 60 ms (production build),
  a small edit ≈ 10 ms. Ids of the new document are translated to the kept blocks (alias map).
* **Frontend modules** (`app/src`): `lib/state.svelte.ts` (global state), `lib/doc.svelte.ts`
  (sync, history, diagnostics, performance numbers), `lib/actions.svelte.ts` (toolbar commands,
  settings), `lib/core.ts` (WASM wrapper), `lib/editor/*` (CodeMirror: stream language,
  completions, lint), `lib/blockly/*` (catalog helpers, custom fields `field_ev3_var` /
  `field_ev3_dropdown`, call/unsupported mutators, permissive connection checker, flyouts,
  editor class, patcher), `lib/sim/*` (controller, LCD scaling, LED patterns, sensor values,
  WebAudio tones), `lib/platform/*` (browser / Tauri), `lib/zoom.ts` (trackpad pinch and
  Ctrl/Cmd + wheel zoom for the block workspace and the text editor's font size; the window-level
  guard that keeps the page itself from zooming), `components/*` (Svelte 5 UI).
* **Test hooks** for Playwright: `window.__ev3perf` (timings), `window.__ev3sim` (simulator
  state + statistics), `window.__ev3test` (current text, text of the block workspace, format),
  `window.__ev3blocks` (block editor).
* Blockly's media (sprites/sounds) is copied from `node_modules` to `public/blockly-media` by
  `npm run media` (part of `dev:web` / `build`); nothing is loaded from the network at runtime.
* **Icons**: Lucide via `@lucide/svelte` (ISC), imported one component per icon
  (`@lucide/svelte/icons/<name>`, tree-shaken), `currentColor`, 16 px in the toolbar and 14 px
  inline, `aria-hidden="true"` next to a visible text label or an `aria-label`/tooltip. UI strings
  (i18n tables, Rust message tables) are plain text without emoji or symbol glyphs; enforced by
  `app/tests/no-emoji.test.ts` and the Rust tests `messages_are_plain_text_without_emoji` (ev3-ir)
  and `catalog_strings_have_no_emoji` (ev3-blocks). The one icon inside Blockly (warning sign
  on unsupported EV3-G blocks) is a `FieldImage` built from Lucide's path data
  (`lib/blockly/register.ts`).
* Interfaces between the parts: `docs/STAGE_B_CONTRACTS.md`.
