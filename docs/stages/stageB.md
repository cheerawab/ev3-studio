# Stage B – Tauri 2 desktop app (the GUI)

Read CLAUDE.md, docs/VERIFIED.md, STATUS.md, docs/ARCHITECTURE.md, docs/LANGUAGE.md first. Stage A (Rust core) is done and verified by Hermes: 186 tests pass, clippy clean, golden tests vs LEGO's assembler ran.

## Orchestrator decisions (do not re-decide)
- App: Tauri 2, frontend TypeScript + Vite + Svelte 5, in `app/` (Rust side `app/src-tauri`). Dev port 5178.
- Block editor: Google Blockly (Apache-2.0) with the `zelos` (Scratch-like) renderer, custom theme, zh-Hant/en labels. Blocks <-> IR conversion lives in RUST in a new crate `ev3-blocks` (IR <-> Blockly JSON serialization, block catalog with colours/categories/i18n keys exported as JSON for the frontend). Text <-> blocks goes through the IR. Unit-test round trips (IR -> blocks JSON -> IR identical) for all examples.
- The frontend must ALSO run in a plain browser (`npm run dev:web` at http://localhost:5178) with the core compiled to WebAssembly (`crates/ev3-wasm`, wasm-bindgen; check / fmt / compile / simulate / export-ev3 / import-ev3). Only brick connection (USB/WiFi/serial) requires Tauri; in the browser those buttons show "需要桌面版". Hermes tests the UI in a real browser this way, so the browser build is a first-class target.
- Simulator runs the real `.rbf` in `ev3-vm` (WASM in the browser, Rust thread or WASM in Tauri – your choice, document it), real-time with the virtual clock; LCD drawn from the VM framebuffer with nearest-neighbour scaling (crisp pixels). Fonts: the app must work without LEGO's font files: ship an ORIGINAL pixel font of the same cell sizes (8x9, 8x8, 16x16, 5x7) drawn by you, and let the user point to the real brick font bmp files (Settings) for exact rendering.
- Save format: `.ev3s` text (canonical) + an optional sidecar `.ev3s.layout.json` for block positions. Opening `.ev3` imports it.
- License: MIT for our code.

## UX goals (the owner is a high-school student; classmates should get it in minutes)
- Layout: left = block palette (categories: 動作 Motors, 感測 Sensors, 控制 Control, 運算 Operators, 變數 Variables, 螢幕 Display, 聲音 Sound, 我的積木 My Blocks), centre = workspace with a Blocks | Text toggle (and a split view), right = simulator (EV3 brick picture with LCD, 6 buttons, status light) + port panel.
- Port panel: the user tells which device is on each port (A-D motors large/medium/none, 1-4 touch/color/ultrasonic/gyro/IR/none); blocks default to those ports; the simulator shows matching controls: motors as draggable dials (dragging = turning the motor by hand, like the fishing game) that also show power when the program drives them; touch = press-and-hold button; color = colour picker + reflected slider; ultrasonic/IR = distance slider; gyro = angle dial. Must work with mouse AND touch.
- Friendlier block logic than EV3-G: sentences in Traditional Chinese ("當 觸碰感測器 1 被按下", "馬達 B 以 50% 功率轉 1 圈"), port and unit drop-downs, inline number fields, hover help, a red badge on blocks with errors (from the IR checker / compiler) and the same diagnostics in the text editor (CodeMirror 6 with syntax highlighting, errors underlined, autocomplete of the API).
- Toolbar: 新增 / 開啟 (.ev3s, .ev3) / 儲存 / 匯出 .ev3 (EV3 Lab) / 編譯 .rbf / 存到 SD 卡資料夾 / 連線主機 (USB/WiFi, desktop only) / 下載並執行 / ▶ 模擬 / ■ 停止. Keyboard shortcuts. Undo/redo across block and text edits.
- Examples gallery: the four examples (hello, motor_touch, dino, fishing) open with one click.
- Performance targets (measure and report in STATUS.md): app start < 2 s, opening fishing.ev3s < 300 ms, block<->text switch < 100 ms, compile < 50 ms, simulator at real time with the LCD at 10 fps (brick behaviour) and the UI at 60 fps.
- i18n: zh-Hant default, English switch in Settings; every string via the table.

## Tests
- Rust: `ev3-blocks` round trips, `ev3-wasm` API tests (wasm-pack test --node or plain cargo tests of the shared API layer).
- Frontend: vitest unit tests for the stores/conversions; a Playwright (chromium) smoke test against `npm run dev:web`: open example fishing -> switch to text and back -> compile -> run the simulator 2 s -> LCD canvas is not blank -> drag motor B dial -> the hook line moves (compare canvas pixels). Keep Playwright headless and close every browser it opens.
- `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `npm run check`, `npm run test`, `npm run build` (web) and `cargo tauri build --debug` (or `npm run tauri build -- --debug`) must succeed; report the bundle path. Do NOT launch the Tauri GUI window yourself (Hermes cannot see it and it may block); building is enough.

## Finish
Update STATUS.md (what works, measured numbers, how Hermes runs the web build and the desktop build, what to check by hand), docs/ARCHITECTURE.md, add a README.md (Traditional Chinese first, English below) with screenshots placeholders. Wait for every sub-agent you start and integrate their work before finishing; `git status` must be clean (no untracked source). Commit, stop.
