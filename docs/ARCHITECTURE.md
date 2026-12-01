# EV3 Studio – architecture (Stage A: Rust core)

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
| `ev3-ir` | program model (`Program`, `Stmt`, `Expr`, `SensorRead` ...), type checker, diagnostics with i18n keys, zh-Hant/en message table | serde |
| `ev3-lang` | text language: lexer, parser (IR + spans + ids), printer (canonical formatting) | ev3-ir |
| `ev3-bytecode` | opcode tables (generated from the firmware headers by `tools/gen_optable.py`), parameter encoder, `Code` builder with labels, `.rbf` image writer/parser, disassembler, `.lms` assembler (byte-identical to LEGO's `assembler.jar`) | serde |
| `ev3-compiler` | IR → `Image` (+ symbol table of globals for tests/GUI watch) | ev3-ir, ev3-bytecode |
| `ev3-vm` | brick simulator executing `.rbf` | ev3-bytecode |
| `ev3-ev3g` | IR → `.ev3` zip (EV3-G 1.4.5), `.ev3` → IR, structural validator (port of check.py) | ev3-ir, zip, roxmltree |
| `ev3-link` | system/direct commands, USB HID / WiFi / serial transports, mock brick, SD-folder save | (hidapi optional) |
| `ev3s` | CLI: `check fmt build run-sim export-ev3 import-ev3 disasm upload` | all |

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
