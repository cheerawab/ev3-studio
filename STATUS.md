# STATUS

Stage A (Rust core, no GUI) – done. Limitations are listed at the end.

Measured at the final Stage A commit:
- `PATH=/opt/homebrew/opt/openjdk/bin:$PATH cargo test --workspace`: **186 passed, 0 failed, 1 ignored**
  (the ignored one is a helper in ev3-ev3g that prints the recipe table).
- `cargo clippy --workspace --all-targets`: no warnings, no errors.
- Golden tests vs LEGO's assembler: **2 of 2 golden test functions ran, 0 skipped**:
  3 of our `.lms` sources + all **5** LEGO firmware apps byte-identical (see below). Without Java
  or without `reference/`, the LEGO-apps test prints `skipped` and passes.

## Crates (details: docs/ARCHITECTURE.md and each crate's README)
| crate | content | tests |
|---|---|---|
| `ev3-ir` | program model (stable block ids, spans), checker, zh-Hant/en message table | 5 unit |
| `ev3-lang` | text language (docs/LANGUAGE.md): lexer with indentation, parser, canonical printer | 12 unit |
| `ev3-bytecode` | opcode/sub-code/enum tables generated from the firmware headers (`tools/gen_optable.py`), encoder, `.rbf` writer/parser, disassembler, `.lms` assembler | 5 unit + 2 golden |
| `ev3-compiler` | IR → `.rbf` | 7 unit + 15 semantics tests executed in ev3-vm |
| `ev3-vm` | simulator executing `.rbf` (crates/ev3-vm/README.md) | 8 unit + 26 integration + 1 doc |
| `ev3-ev3g` | `.ev3` export, import, validator (port of check.py), probe set (crates/ev3-ev3g/README.md) | 26 unit (+1 ignored) |
| `ev3-link` | system/direct commands, USB HID / WiFi / serial transports, mock brick, SD-folder save (crates/ev3-link/README.md) | 39 unit + 15 dev-kit examples + 14 mock flow + 2 doc |
| `ev3s` | CLI `check fmt build disasm run-sim export-ev3 import-ev3 upload probes` | 1 unit + 3 CLI + 5 example end-to-end |

## Examples (`examples/*.ev3s`) – all pass end to end
`crates/ev3s/tests/examples.rs`: text → IR → `.rbf` → ev3-vm with scripted inputs and assertions →
`.ev3` export → validator (0 problems).
- `hello` – frame + "Hello, EV3!" on the displayed LCD, 440 Hz tone logged, program ends.
- `motor_touch` – holding touch 1 turns motor B (>200° in 1 s), releasing stops it, "deg N" text,
  CENTER ends the program.
- `dino` (buttons only) – without input the first cactus ends the game ("GAME OVER", score 0);
  pressing CENTER makes the dino jump (y > 10).
- `fishing` (Fish Duel, port of reference/py-generator/fishing3.py: P1 motor B + touch 1, P2 motor C
  + touch 2, motor angle = hook depth, hold touch to catch, hooked fish pulls the motor, reel up to
  score, 90 s round, no screen clear in the loop) – the water line and P1's fishing line are present
  on every displayed frame sampled every 13 ms for 1.9 s (no flicker); the fish is hooked at the
  hook; with the hand released the hooked fish pulls the motor > 20° deeper in 0.5 s; reeling to the
  surface gives P1 one point and a 1200 Hz beep; after 90 s "TIME UP!" appears, motors are stopped,
  and the frame rate is between 10 and 30 loops/s (40 ms wait per frame).

## Testing – what is tested how
### Tested by unit/integration tests (our code against itself)
- Text language: canonical text → IR → text identical; IR → text → IR identical (normalised);
  errors carry line/column in zh-Hant and English; several errors per run.
- Compiler: every object of every construct decodes with the firmware parameter templates to
  exactly its end; display UPDATE rule; sync turn ratios equal the c_output.c header examples.
- Compiler + VM (`crates/ev3-compiler/tests/vm_semantics.rs`): arithmetic incl. fmod sign and
  degrees trig, control flow, booleans, text joining (incl. a 3×60-byte join cut to 63 bytes
  without overwriting the next variable), arrays, user blocks with number/text/bool parameters,
  two threads, waits/timers, buttons, motors (degrees/rotations/tank), sensors incl. gyro reset,
  display + sound, "clear + redraw every frame never reaches the LCD half drawn", `stop`.
- EV3-G: every exported program passes the validator; export → import round trips for all IR
  constructs and for the four examples; the three known-good template `.ev3` files and all
  samples-mindpile programs pass our validator and import without errors (skipped if `reference/`
  is missing).
- ev3-link: packet bytes equal the Communication Developer Kit examples; upload/list/run/stop
  against the in-process mock brick (which follows c_com.c).

### Tested against LEGO assembler / firmware source
- Golden: `tests/golden/g1_basics.lms`, `g2_ui.lms`, `g3_calls.lms` (ours) were assembled by LEGO's
  `assembler.jar` (`tools/make_golden.sh`; `.rbf` committed) – our encoder's images are
  byte-identical. LEGO's five firmware apps (Motor Control, Port View, IR Control, Demo, Brick
  Program) are assembled by the jar at test time and match ours byte for byte.
- The compiler with `--lms-strings` produces the same bytes as the LEGO-assembled `.lms` of the same
  program; the default uses the documented `LCS` (0x84) string prefix, which the firmware treats like
  0x80 (`PrimParPointer`).
- VM and compiler semantics follow the firmware C source (function names cited in the code):
  scheduler, parameter decoding, c_math/c_move/c_compare/c_branch, c_memory arrays, c_ui drawing,
  fonts and UPDATE/10 fps push, c_output sync/step commands, c_input READY_SI, RANDOM,
  VALUE_TO_STRING. The VM itself was not compared with a running brick.

### Untested (needs a real brick / real EV3-G)
- No `.rbf` from this compiler has run on a real brick yet. VM speed (instructions/s), motor
  physics and sensor mode-switch time are estimates (crates/ev3-vm/README.md).
- USB HID framing, WiFi handshake, Bluetooth serial (crates/ev3-link/README.md).
- No exported `.ev3` has been opened in real EV3-G yet.

## Hermes: please verify
### On the real brick
Build: `tools/export_ev3g_check.sh` also writes `out/brick/{hello,motor_touch,dino,fishing}.rbf`.
Upload: `cargo run -p ev3s --features usb -- upload examples/hello.ev3s --project Studio --usb --run`
(or `--wifi`, `--serial /dev/tty.EV3-SerialPort`), or copy the `.rbf` into a folder on the SD card
(`ev3s upload FILE --project Studio --sd /Volumes/<card>`), then start it from the brick menu.
1. `hello`: frame + "Hello, EV3!" (bold font), 440 Hz beep, ends after 3 s.
2. `motor_touch`: motor B runs while touch 1 is held, light green/orange, "deg N" updates without
   flicker, CENTER ends.
3. `dino`: playable with CENTER/UP, no flicker.
4. `fishing`: hook follows the motor, catching, a hooked fish pulls the motor, scoring, 90 s round,
   end screen. **Report the `loop/s` value on the end screen** (~24 expected with our 40 ms frame
   wait; much lower means the brick is slower than the simulator's estimate).
5. The program shows up in the brick file browser under `Studio` and starts from there.
6. Sensors are read with `INPUT_DEVICE READY_SI`, type 0 (keep): check touch and, if available,
   colour/ultrasonic/gyro values and the gyro reset (rate mode then angle mode).
7. Directions: `motor.B.on_for_degrees(50, -360)` turns backwards; `steer.BC.on(50, 50)` should turn
   right (B = left motor).
8. USB/WiFi/serial upload paths at all (ev3-link is only tested against the mock brick).

### In real EV3-G 1.4.5 – open each file, report which open / crash / load time
Generated by `tools/export_ev3g_check.sh` into `out/ev3g-check/` (gitignored). None contains
Activity files. Block recipe status ([opened]/[sample]/[vix]) is in crates/ev3-ev3g/README.md.
| file | blocks / Program.ev3p | exercises |
|---|---|---|
| `hello.ev3` | 5 / 11 KB | Display Rect with Clear Screen, Display Text (bold), Play Tone (wait), Wait time |
| `motor_touch.ev3` | 19 / 38 KB | Loop with Loop Interrupt (ToggleInterrupt), Logic switch on Touch Compare, Large Motor Unlimited / Stop, LED on/off, Rotation Value, Text merge (ConcatenateStrings) wired into Display Text, Button Compare, variables |
| `dino.ev3` | 86 / 172 KB | nested loops (StopNever, StopIfTrue), 6 Logic switches (CaseSelector_Boolean), Math Advanced ×9, Compare/And/Or/Not, Boolean and number variables, Play Tone (no wait), Button Compare |
| `fishing.ev3` | 184 / 368 KB | everything above plus Unregulated Motor (RawMotorOn), Rotation Reset/Value, Touch Compare values, Timer Reset/Value, Random ×3, Math Advanced ×26, Display Line ×8, inlined My Block (`new_fish`). Larger than the old ~100-block guideline; VERIFIED.md reports a 224-block / 389 KB program opening fine without Activity (23–31 s load), so expect a long load. |
| `probes/probe_01 … probe_46_*.ev3` | tiny | one construct each (list in crates/ev3-ev3g/README.md "Probe set"): when a big file crashes, the probes that crash name the bad recipe |

## Decisions
- File extension `.ev3s`; canonical order vars, defs, threads, main; 4-space indent.
- Variables are global, typed by their constant initial value, set before threads start. User blocks
  have typed input parameters and no return value; recursion is an error (SUBCALLs are not re-entrant).
- Numbers are DATAF (like EV3-G); text buffers 64 bytes, texts ≤ 63 bytes (firmware `STRINGS ADD` is an
  unbounded `sprintf`, so the compiler cuts before joining); arrays are firmware handles.
- `%` is C fmod; trig in degrees (firmware).
- Display rule (docs/ARCHITECTURE.md): UPDATE at loop entry/back edges, before waits/blocking commands
  and at thread end, only if something was drawn since the last one.
- `wait until` polls every 1 ms. Unlimited moves use OUTPUT_STEP_SYNC with step 0 (= infinite);
  tank speeds become speed + turn ratio per c_output.c. Gyro reset = rate mode then angle mode.
- Compiler emits `LCS` (0x84) strings by default; `--lms-strings` reproduces LEGO's 0x80.
- EV3-G export: no Activity; My Blocks inlined at each call (parameters become hidden globals
  `<block>_<param>`); comments dropped (no verified comment block); `forever:` ending in
  `if c: break` becomes a loop with a logic stop condition.
- ev3-link: names ASCII ≤ 31 chars, packets ≤ 1024 bytes, `save_to_sd_folder` requires the card folder
  to exist and never writes at its root.

## Not done / limitations
- EV3-G export: `repeat n` with a computed count < 1 still runs once (EV3-G count loops are
  do-while); text comparison only as `text == "literal"`; `button.back` cannot be exported.
- Imported EV3-G blocks we cannot model become `Unsupported` (XML kept for export); data wires into
  them are lost (warning). In text they print as a marker comment, so going through text loses them.
- No sound files, data logging, Bluetooth messaging, file I/O blocks yet.
- The back button aborts programs on the real brick, so `button.back` is rarely observable.

## Open questions
- Real VM speed (instructions/s) and the `loop/s` of the fishing game on the brick.
- Which [vix]/[sample] recipes EV3-G accepts (probe results).
