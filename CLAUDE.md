# EV3 Studio

A fast, friendly replacement for LEGO MINDSTORMS EV3 Lab (EV3-G), written in Rust.
Desktop app: Tauri 2 (Rust core + web UI). Targets Windows and macOS.

## Goals (owner's words, translated)
- Higher performance than EV3 Lab and a friendlier control interface.
- Programming with blocks AND text, switchable both ways. Blocks must be as simple as Scratch, or better: easier-to-understand block logic.
- Two ways to get a program onto the brick: compile directly to `.rbf` and upload to the brick, AND export a `.ev3` project that EV3 Lab (EV3-G 1.4.5) can open.
- Built-in simulator so programs can be tried without the brick.

## Read first (every stage)
1. `STATUS.md` – what is done, what is next, open questions.
2. `docs/VERIFIED.md` – facts measured on real software/hardware. It WINS over your own reasoning, forum posts, or memory.
3. `docs/ARCHITECTURE.md` (create/keep updated) – crate layout and data flow.
4. The stage prompt you were given.

## Reference material (gitignored, read-only) in `reference/`
- `pdf/EV3_Firmware_Developer_Kit.pdf` – official bytecode / .rbf format / system commands (THE spec for the compiler and VM).
- `pdf/EV3_Communication_Developer_Kit.pdf` – direct/system commands over USB/BT/WiFi.
- `lms2012/vm-source/` – LEGO firmware VM C source (bytecodes.h/.c, lms2012.c/h, c_math, c_move, c_branch, c_compare, c_timer...). `lms2012/c_ui`, `c_output`, `c_input`, `c_memory`, `c_com` – other firmware modules. Use them to match exact semantics (opcode encodings, parameter encodings, LCD drawing, fonts, file handling).
- `lms2012/lmsasm/assembler.jar` – LEGO's official `.lms` -> `.rbf` assembler (Java; `java -jar assembler.jar <name-without-.lms>`; Java: `/opt/homebrew/opt/openjdk/bin/java`). `lms2012/apps-lms/` – real `.lms` programs from the firmware (Brick Program, Motor Control, Port View, ui...). Use the assembler as a golden reference for your own encoder.
- `fonts/` – real brick font bitmaps (normal 8x9, bold 8x8, large 16x16; 16 glyphs per row from 0x20).
- `ev3g-blocks/blocks.xml` – EV3-G block catalog (PolyGroup > Block > Mode, parameters, .vix targets). `ev3g-blocks/vix/` – 473 EV3-G block implementation sources (.vix XML) – shows which firmware ops each EV3-G block calls.
- `ev3-template/` – a real EV3-G-saved project (unzipped) + three generated `.ev3` files that are KNOWN to open in EV3-G.
- `samples-mindpile/` – real EV3-G-saved `.ev3p` programs covering many blocks.
- `py-generator/` – the owner's previous Python generator that writes EV3-G-openable `.ev3` (ev3lib.py: block factories, wire routing incl. fan-out, XML render, project writer, Python simulator; check.py: structural checker; fishing3.py/tetris.py: real games; sim_template.html: phone simulator; skill-references/*.md: hard-won notes about EV3-G XML). Port its knowledge; do not import Python at runtime.

## Standing rules
- Nobody can answer questions during a run. Pick sensible defaults, record them in STATUS.md under "Decisions".
- Never launch GUI apps you cannot close, never kill processes you did not start, never touch anything outside this repo except build caches. Dev server port: 5178.
- Be frugal with the machine (it is shared): no `cargo build --release` loops, prefer `cargo check`/`cargo test -p <crate>`.
- No network calls at runtime of the app except the user-triggered brick connection. Development may download crates/npm packages.
- Licensing: the app code is ours (MIT). Do NOT vendor LEGO's firmware sources, PDFs, .vix files or assembler into the repo; `reference/` stays gitignored. Small facts (opcode numbers, enum values, XML shapes) may be re-expressed in our own code. Brick fonts: load from a user-supplied/extracted file at runtime or re-draw an original font; do not commit LEGO's font bitmaps.
- UI language: Traditional Chinese (zh-Hant) first, English second; all strings through an i18n table.
- Tests: every crate has unit tests; compiler outputs get golden tests; `.ev3` export gets a structural checker (port of check.py) run in tests.
- Commit at the end of each stage (and at sensible checkpoints) with the user's global git identity (do not set user.name/email). End commit messages with `Co-authored-by: Claude <noreply@anthropic.com>`. Do not push; Hermes pushes.
- At the end of every stage: update STATUS.md (done / not done / what Hermes must verify on real hardware or in real EV3-G), commit, stop.
- Truthfulness: in STATUS.md separate "tested by unit tests", "tested against LEGO assembler/firmware source", and "untested (needs real brick / real EV3-G)".
