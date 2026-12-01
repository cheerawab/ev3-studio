# Stage A – continuation (orchestrator found the stage incomplete)

Hermes re-ran the checks after your previous run ended. Facts (measured, not opinions):

- `cargo test --workspace` FAILS: `error[E0583]: file not found for module 'ops'` in `ev3-vm` (crates/ev3-vm/src has cfmt.rs devices.rs font.rs lcd.rs lib.rs vm.rs, no ops.rs).
- `crates/ev3-ev3g/src/lib.rs` is 16 bytes: the modules (diagram, equation, export, project, recipes, validate, xmlw) exist as files but are not wired in; cargo warns that its dependencies ev3-ir, roxmltree, zip are unused.
- `crates/ev3-vm/`, `crates/ev3-ev3g/`, `crates/ev3s/` and `Cargo.lock` are untracked (never committed). Your STATUS.md (uncommitted edit) claims tests pass and examples run in the VM and export to .ev3 – that was not true when the run ended. The parallel agents you launched for the VM and the EV3-G export were apparently cut off when the main session ended.

Do now:
1. Finish `ev3-vm` (all opcodes the compiler emits, scheduler, LCD, devices, cost model) and `ev3-ev3g` (export + import + validator + probes) and the `ev3s` CLI exactly as specified in docs/stages/stageA.md. Do NOT run sub-agents in the background and then end the session: if you use sub-agents, wait for every one to finish and integrate/verify their work yourself before you finish.
2. Make `cargo test --workspace` and `cargo clippy --workspace --all-targets` pass from a clean state (`PATH=/opt/homebrew/opt/openjdk/bin:$PATH` so the golden tests against LEGO's assembler run instead of skipping; say in STATUS.md how many golden tests ran vs skipped).
3. Make the four examples really pass end to end (compile -> run in ev3-vm with scripted inputs + assertions -> export .ev3 -> validator) and write the exported `.ev3` files for Hermes to open in real EV3-G into `out/ev3g-check/` (gitignored) – list them in STATUS.md "In real EV3-G" with what each one exercises. Also export the probe set there.
4. Rewrite STATUS.md so every claim is true at the final commit; the final message must list the exact commands Hermes should run to verify.
5. Commit everything (no untracked source files left), stop.
