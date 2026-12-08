# STATUS

Stage B (GUI: Tauri 2 + Svelte 5 + Blockly, core in WebAssembly) – done. Stage A (Rust core)
details follow further below.

## Fish Duel DX: background tune and a settings screen
- Tune: 32 notes played by the sound thread between jingles (volume 25, faster in the last 15 s,
  silent while paused). The final `else:` of the jingle chain became `elif cur == 13:`.
- Settings (RIGHT on the title; UP/DOWN row, LEFT/RIGHT change, CENTER back): round time
  60/90/30 s, tune, jingles, shark. Kept until the program ends (nothing is stored on the brick).
- They travel in the low 5 bits of `rp_seed`, so the full replay plays with the same settings
  without a change of format; the small QR code says the round length in its format number
  (1, 3, 5 = 60, 90, 30 s) and the page's director follows it (`ROUND`, `TOTAL` are set by
  `decode`). Test `settings_change_the_round` (menu, 30 s round, no shark, no tune, replay equal).
- A 90 s round was only run once in the simulator (3 pages with sparse moves); real play will
  need more pages. The event replay has no tune.

## Panning a big program was jerky: off-screen blocks are no longer painted
- Measured in Chrome with Fish Duel DX (6,343 Blockly blocks with the value blocks, 54,574 SVG
  elements): each pan step took 67-91 ms (median, several runs), nearly all of it the browser
  painting the whole SVG again; Blockly's own script was under 4 ms a frame.
- `app/src/lib/blockly/cull.ts`: statement blocks away from the view (half a screen of margin) get
  `display: none` on their own parts (class `ev3-off`); followed from `workspace.translate`, so it
  keeps up with every pan and zoom step. A dragged stack is left alone. After: 8 ms a frame
  (the screen's rate), also with real wheel events and a fast pan through the long stacks.
- Checked in Chrome: nothing in view is hidden after panning, zooming out to 0.3, dragging a
  74-block stack and dropping it. Not measured in the desktop app's own web view (WKWebView,
  WebView2), and no automated test (vitest has no layout).
- Not changed: opening the file still takes several seconds, and a zoom far out shows nearly
  everything, so little can be skipped there.

## Fixes after the owner tried 0.1.2 on Windows
- "Make a block" did nothing for a name with a space, a symbol or a leading digit, and made a
  second block for a name in use: both now say why (also for variables). Enter that confirms an
  input method's choice no longer closes the dialog (not reproduced on Windows; precaution).
- Export to .ev3 wrote Chinese variable names as they were. EV3-G 1.4.5 only accepts
  `0-9 a-z A-Z`, space, `_`, `-` (decompiled `VariableCreator`, NationalInstruments.X3.X3VI.Design);
  its project parser does not check names on load, so whether such a file fails to open is
  not proven, but it is outside what EV3-G can make. The export now renames those variables
  (`v1`, `v2` ...; warning `ev3g.var_names` lists them). The owner's report "EV3 Lab cannot
  open the file, Chinese variable names or something else" is otherwise still open: no export
  of EV3 Studio has been confirmed in real EV3-G yet.

## Job: Fish Duel DX – full replay from recorded moves (several pages of a big QR code)
Owner's request: a general replay instead of one that acts out events; several QR codes, the
web page asks for the next page ("掃完一個後要求按主機按鈕翻頁"). Built without the brick; a scan
test program for the real LCD was handed over (2 px vs 3 px squares), result not known yet.

- **Measured first** (`crates/ev3s/examples/dx_trace.rs`, hand-like players in the simulator):
  the moves of a 60 s round need 380 (no tremor at all) to 870 bytes (wild spinning), about
  550 for a normal player; close to what an arithmetic coder would reach. One QR code that
  the LCD can show holds about 206 bytes, so one code is never enough: 2 to 5 pages.
- **The game is now deterministic from the countdown on** (`tools/fish_duel_dx/replay.ev3s.in`,
  inserted at `#@REPLAY`): ticks of 0.1 s (`tick()`: waits on timer 1, latches short touch
  presses, leaves every second picture out when the brick is slow, never a tick), own random
  numbers (`rnd()`, x = (75 x + 74) mod 65537, seed from the title screen's clock), no `sin`
  in the logic, `reset_world()`. Inputs are read once per tick by `rp_sample()`: reel steps of
  3 degrees (-60..60 per tick) and the two touch sensors.
- **Recorder on the brick**: four bit streams (10 bits per number): reels = rest runs
  (Exp-Golomb order 2) / change of the step as adaptive Rice code with escape; touch = ticks
  until the next change. `rp_pack()` adds a header (format, program number, seed, ticks,
  check value, stream lengths).
- **Big QR code** (`tools/fish_duel_dx/qr10.py`, checked against the `qrcode` package):
  version 10, level L, mask 0, four Reed-Solomon blocks, 2 x 2 pixels per square (114 px).
  Link prefix + 334 characters = 167 numbers: seed % 1024, page * 32 + pages - 1, 165 numbers
  of the recording. UP on the result screen; CENTER next page, LEFT back, DOWN returns to the
  result screen (the small code on DOWN is still there, and also returns to the result screen
  now). First page in the simulator: about 460,000 VM instructions.
- **Replay = the same program**: started with LEFT + RIGHT held down it sets `rp_mode = 1`,
  waits for `rp_log` (four numbers per tick) and `rp_seed`, then plays the round from them.
  `crates/ev3-replay` (new, also WebAssembly for the page) does that in `ev3-vm` and returns a
  film: LCD and brick light 10 times per second, all tones. `Vm::set_global_f32` /
  `set_array_f32` are new. The program's `rp_check` (from scores and fish) must equal the
  recorded one, else the page warns.
- **Page** (`site/`, see `site/README.md`): `pages.js` (links, collecting pages, decoder),
  `film.js`, `scan.js` (camera: `BarcodeDetector` or the vendored jsQR), `main.js` (both kinds
  of replay in one player). Pages scanned with the phone's camera app one by one are kept in
  localStorage for 30 minutes, so the in-page camera is optional. The program is found by its
  number in `site/replay/programs/` (`build.py` writes the current one; `rp_prog` is the CRC
  of the source).
- Tests: the bot test plays on a slow simulated brick (pictures get left out), reads every page
  with `rqrr`, decodes it, compares with the moves the game took, replays in a fresh VM (same
  end state including the random number generator, all 600 pictures drawn), makes the film,
  and keeps `site/replay/testdata/round.json` current (`FISH_DX_FIXTURE=1`). vitest
  `replay-full.test.ts`: page collection, decoder, film through the WebAssembly build.
  By hand: the page in Chrome (first page by link, the others through `scanned()`), jsQR on
  the simulated page pictures (reads them also with low contrast, tilted, small; not with
  heavy blur).
- **Not tested**: everything on a real brick (does a phone read 2 px squares on the LCD; how
  long a page takes; whether the brick keeps 10 ticks per second; whether its float results
  equal the simulator's, which the replay needs: + - * / floor and % only, by design); the
  camera in the page on any phone; iOS/Android video recording.
- Older links (94 characters) still work; programs from before this change have no `rp_*`.
- **Inputs are no longer fixed to motors B, C and touch 1, 2** (owner: 把寫死的BC12改掉). A
  program lists its channels in one place (`CHANNELS` in `build.py`: `reel(expr, step)`,
  `value(expr, step)`, `switch(expr)`, up to 8, any expression of the language);
  `tools/fish_duel_dx/replay.py` makes the blocks that depend on them and inserts them into
  `replay.ev3s.in`. The recording's header (format 2) lists the kind of every channel, so the
  decoder (`site/replay/pages.js`), `ev3-replay` and the page know nothing about ports.
  Second program as proof: `crates/ev3s/tests/data/replay_demo.ev3s` (distance, motor A, button
  up, touch 3, reflected light; made by `python3 tools/fish_duel_dx/replay.py`), test
  `replay_recorder.rs`; it found that a negative check number corrupted the header (now
  `floor(abs(check)) % 1024`). Still specific to the fishing game: the page's title and texts.

## Job: Fish Duel DX – pause, QR code of the round, replay web page
Owner's requests: 按主機中間按鈕可以暫停遊戲; 加入 qr code 編碼器，遊戲結束後生成 QR code，可以生成遊戲回放影片.
Decisions (asked): encoder only inside the game (not a new EV3 Studio block); page on GitHub
Pages of this repo; built without waiting for a scan test on the real brick.

- **Pause**: CENTER during the round. Reels coast, clock/animation/reel positions continue
  where they were (`pause_t`, `last`, `p_last`).
- **Event log**: the game records up to 44 events (`ev`, `log_ev`): fish landed (kind 0-3),
  got away, eaten by the shark, shark starts to cross; each `((time step 0..91) * 7 + kind) * 2
  + player`. The double-points switch moved before `player()` so points follow from the step.
- **QR code on the brick** (DOWN on the result screen), all in the .ev3s language
  (`tools/fish_duel_dx/qr.py` has the format, the small tables and a reference encoder that is
  checked against the `qrcode` Python package): version 5, level L, mask 0, 3 x 3 pixels per
  square (111 px). Content = `https://cheerawab.github.io/ev3-studio/#` (byte mode) + 94
  characters 0-9 A-Z (alphanumeric mode) = 47 pairs: 2 scores, format + count, 44 events.
  `qr_tables()` builds the XOR table and GF(256) log/exp tables on first use (the language has
  no bit operations and big array literals make huge blocks), `make_qr()` fills the data
  codewords and does the Reed-Solomon division, `draw_qr()` walks the data squares.
  Simulator: about 194,000 VM instructions for the first code. Time on a real brick: unknown.
- **Replay page** `site/` → <https://cheerawab.github.io/ev3-studio/> (workflow
  `.github/workflows/pages.yml`, plain ES modules, no build step):
  - `replay/game.gen.js`: the game's variables and blocks transpiled to JavaScript by
    `tools/fish_duel_dx/webpage.py`, so the page draws with the same code as the brick;
    `replay/data.gen.js`: the simulator's own fonts, the Chinese glyphs in use, the jingles;
  - `replay/lcd.js`: port of the firmware drawing routines (from `crates/ev3-vm/src/lcd.rs`)
    and of the compiler's text layout;
  - `replay/director.js`: makes a round in which exactly the logged events happen at the logged
    times; fish routes and hook movement between events are invented (same link = same film);
  - `replay/main.js`: player, sound (WebAudio square waves), "製作影片" (MediaRecorder on the
    canvas + sound, mp4 or webm depending on the browser).
- Tests: the bot test presses DOWN, reads the QR code on the simulated LCD with the `rqrr`
  crate and checks that the link equals scores + event log and that the events add up to the
  scores; vitest `replay-site.test.ts` plays that link through the director (every event shown
  within one time step, same scores, deterministic). By hand: OpenCV also reads the picture
  (also blurred with low contrast); Chrome on macOS recorded a 72 s h264 + aac mp4.
- **Not tested**: scanning the real LCD with a phone (contrast, 0.75 mm squares); how long
  the brick needs for the code; Safari / iOS and Android video recording; more than 44 events
  in a round are cut off (the page then shows the link's final scores at the end).

## Job: Chinese text on the screen (glyphs built into the compiler)
Owner's request: 讓 EV3 Studio 可以自動轉換中文字.

- `screen.text("釣魚 " + n + " 條", 0, 0)` just works. The brick fonts are ASCII only, so the
  compiler draws every other character from a table of 11×11 pixel glyphs (`crates/ev3-glyphs`,
  10,111 glyphs, 9,159 Chinese characters; converted from the OFL font Cubic 11 by
  `tools/glyph_font/build.py`). Rules for the user: `docs/LANGUAGE.md` → "Chinese and other
  non-ASCII text".
- How (`crates/ev3-compiler/src/codegen.rs`, `crates/ev3-ir/src/text.rs`):
  - each used character becomes one subcall object `GLYPH_xxxx_s(fg, bg, x, y)`: background
    cell + the glyph covered with filled rectangles (about a dozen `UI_DRAW FILLRECT` for a
    Chinese character). Scale 2 (large font) is a second object;
  - a text whose changing pieces are numbers is laid out at compile time (`text_pieces`);
  - a text with a text variable/parameter goes to `TEXT_s`, a routine that decodes UTF-8 on the
    brick (`READ8`), finds the glyph by binary search over the characters the program's texts
    contain and falls back to plain drawing when the value is all ASCII;
  - programs without non-ASCII text compile to the same bytes as before.
- Measured: 18 different characters add 3.3 KB to the `.rbf` (≈185 bytes each); the text
  routine adds ≈450 bytes; the WASM core grew from 2.09 MB to 2.43 MB.
- Checker: `check.no_glyph` warning for characters outside the table (drawn as a box). EV3-G
  export: warning `ev3g.text_glyphs` + a toast (EV3-G cannot show them).
- GUI: the drag overlay sizes Chinese text (12 px per character); Settings → About shows the
  font notice and licence (the glyph table stays under SIL OFL 1.1).
- `examples/fish_duel_dx.ev3s` now has Chinese texts (title, 開始！, 時間到！, 獲勝, 收線！ ...);
  its bot test checks the glyph pixels on the displayed frames.
- Tests: `ev3-glyphs` (table format, 國 pixel for pixel, rectangles cover exactly the ink),
  `ev3-compiler` (6 tests against the VM: layout with letters/numbers, large font, inverse,
  text variables/parameters, missing glyph box + warning, long texts), `ev3-ev3g` (warning),
  vitest (text ⇄ blocks, simulate in WASM, overlay size).
- Checked against the firmware source (`reference/lms2012`): `dLcdFillRect` clips per pixel;
  `dLcdDrawChar` has a per-pixel path for x not on a byte boundary; `opREAD8`/`opWRITE8`;
  `CopyParsToLocals` (string parameter, 16-bit alignment: the parameter order keeps offsets
  aligned); `ObjectCall` makes a second caller wait while a glyph object is busy.
- **Not tested on a real brick** (none here): drawing speed with many characters per frame
  (every character is one `CALL`, which costs a scheduler round when other threads are busy).

## Job: simulator "reset state" button (after the pinch job)
Owner's request: 再新增一個重設狀態按鈕 可以重設馬達跟一些感測器狀態 (`docs/stages/job-reset.md`).

Where:
- **Simulator bar** (the line above the brick, right end, always visible): button 「重設狀態」 /
  "Reset state" with the Lucide `rotate-ccw` icon and a tooltip that explains it. When the panel
  is narrower than 360 px (window below 1100 px → 320 px panel) only the icon is shown (CSS
  container query; the name stays in `aria-label` and the tooltip).
- **Shortcut Ctrl+Shift+R** (macOS: Cmd+Shift+R), anywhere in the window; a toast says what was
  reset.
- **Per port**: a small `rotate-ccw` icon button right of the device menu of every port card that
  has a device: resets only that motor / sensor (same rules as below, never touches the screen,
  time or status).

What is reset:

| | program running | stopped, finished or error |
|---|---|---|
| motors A–D | shaft 0°, both tacho counters 0, speed 0, power 0 (a running motor command is cancelled; a program waiting for a "turn N degrees" block goes on; a synchronised partner stops too), let go; dial 0° | dial 0° (applied at the next start) |
| sensor controls 1–4 | defaults: touch released and "keep pressed" off, bump count 0; colour none, reflected 50 %, ambient 20 %; ultrasonic 50 cm; IR proximity 50; gyro angle 0 (also relative to the program's last gyro mode change) and rate 0 | the same defaults |
| brick buttons | released (also the pressed/bumped state the program reads) | released |
| status light | green pulse (the default while a program runs) | off (idle) |
| LCD | kept (the program's picture) | cleared (idle screen) |
| time / timers | kept, the program's timers go on | time 0 |
| status | stays "running" | 已停止 / Stopped (a finished or error message goes away) |
| not touched | program variables, timers, sound, sensor kinds and modes chosen by the program, motor polarity and last speed/power set by the program, device choice per port | device choice per port |

Implementation:
- `ev3-vm`: `Vm::reset_devices()`, `Vm::reset_motor(0..3)`, `Vm::reset_sensor(1..4)`
  (`Motor/Sensor/Ui::reset_hw` in `devices.rs`; documented in `crates/ev3-vm/README.md`).
- `ev3-wasm`: `Sim.reset_devices / reset_motor / reset_sensor`; `core.ts` `Sim.resetDevices /
  resetMotor / resetSensor` (contract updated in `docs/STAGE_B_CONTRACTS.md`).
- `SimController.resetState()`, `resetMotor(i)`, `resetSensor(p)`, `isResetStateKey(e)`;
  `actions.resetSim()` (toast); `App.svelte` shortcut; buttons in `Simulator.svelte` and
  `PortPanel.svelte`; strings `sim.reset`, `sim.resetHelp`, `sim.resetDone`,
  `sim.resetDoneRunning`, `sim.resetMotor`, `sim.resetSensor` (zh-Hant + en, no emoji).
- The WASM package was rebuilt with `npm run wasm` (and again by `npm run build`), so the running
  `tauri dev` loads the new functions.

Decisions:
- While running only the hardware is reset (as the job suggested: picking the robot up and
  putting it back). Motors are stopped (power 0), not left driven; the program's next motor block
  starts them again. A cancelled "turn N degrees / seconds" counts as finished, so the program does
  not hang. Settings the program made (polarity, last power) are kept, so its next motor command
  behaves as before.
- When no program runs, reset = hardware reset + `stop()` (idle screen, time 0, status stopped),
  also from "finished" and "error": the virtual timers belong to the program, and the idle screen
  is what the simulator shows when nothing runs.
- The VM sets every sensor value to 0 (its start state); the controller pushes the defaults of its
  controls in the same call, before the next VM step, so the program never reads the zeros. Side
  effect: the sensor's change counter (`INPUT_DEVICE GET_CHANGES`) counts those pushed values;
  the EV3 Studio compiler never emits GET_CHANGES/GET_BUMPS.
- Shortcut Ctrl/Cmd+Shift+R: not used by the app, CodeMirror (installed keymaps searched) or
  Blockly. In a browser it is "hard reload"; the handler calls `preventDefault` like the existing
  F5 shortcut. Tauri's default macOS menu has no reload item.
- Per-port reset is shown only for ports with a device. The gyro card's existing 「歸零」 button
  is unchanged (it only turns the dial to 0°; the per-port reset also clears the rate and the
  program-side offset).

| check (this job) | result |
|---|---|
| `PATH=/opt/homebrew/opt/openjdk/bin:$PATH cargo test --workspace` | **245 passed, 0 failed, 1 ignored** (+7: ev3-vm 3 unit + 3 integration, ev3-wasm 1) |
| `cargo clippy --workspace --all-targets` | no warnings |
| `npm run check` | 0 errors, 0 warnings |
| `npm run test` | **91 passed** in 12 files (+4 in `sim-controller.test.ts`, +1 in `sim-wasm.test.ts`) |
| `npm run build` | ok (JS 1.41 MB / 418 KB gzip, WASM 2.09 MB / 665 KB gzip) |
| `npx playwright test` | not run (job instructions) |

Testing levels:
- **Tested by unit tests**: ev3-vm `devices.rs` (motor reset keeps polarity / speed / owner and the
  next START uses them, out-of-range port ignored; sensor reset keeps kind and mode, clears the
  gyro offset; buttons released incl. state bits, LED default running / ended); ev3-vm
  integration tests with assembled `.lms` programs (a running program reads tacho 0, gyro 0, bump
  count 0, touch released, ENTER released after the reset while its loop and the clock go on, LED
  back to green pulse; a STEP command is cancelled and OUTPUT_READY returns; reset of one motor /
  one sensor leaves the others alone; a SYNC partner stops; after the end the LED stays green);
  ev3-wasm binding with the compiled `motor_touch` example; vitest controller with a fake Sim
  (running: one `resetDevices` call, defaults pushed only to attached sensors, no second button
  release, same Sim / clock / screen, no gyro-rate jump; not running: idle screen, time 0, next
  start at 0°, error cleared; per-port; shortcut keys); vitest with the real WASM VM
  (`motor_touch`: motor B back to 0° and stays off because the touch was released, program keeps
  running and drawing, holding touch again drives B, per-port motor reset).
- **Tested against LEGO firmware source**: not applicable – a real brick has no "reset state";
  this is a simulator feature (the counter/bump semantics reuse the existing CLR_ALL model).
- **Untested**: look and placement of the buttons in the real app (no Playwright run, no
  screenshot, app not launched per job instructions); the shortcut inside WKWebView / WebView2
  and in browsers (whether every browser lets the page cancel Ctrl/Cmd+Shift+R).

Please check by hand:
1. Desktop app: the 「重設狀態」 button at the right end of the simulator bar and its tooltip; with
   a narrow window only the icon. Run `motor_touch` with 「保持按下」 on touch 1 (motor B turns),
   click 重設狀態 → dial B back to 0°, 「保持按下」 off, motor B stays stopped, the program keeps
   running (time keeps counting, screen shows "deg 0"). After 停止 or when the program has ended
   → screen blank, time 0:00.0.
2. Cmd+Shift+R on the MacBook (Ctrl+Shift+R on Windows) does the same, shows a toast and does
   not reload the window (Windows WebView2 especially).
3. The small reset icons in the port cards: alignment next to the device menu, each resets only
   its own port.

## Job: trackpad pinch zoom (after the icons job)
Owner's request: 新增可以觸控板雙指滑動放大縮小 (`docs/stages/job-pinch.md`).

What each gesture does now:

| area | trackpad pinch | two-finger slide / mouse wheel | Ctrl or Cmd + mouse wheel | zoom +/-/reset buttons |
|---|---|---|---|---|
| block workspace | zooms around the pointer, proportional to the fingers, scale 0.3–2 (unchanged range) | scrolls (vertical and horizontal; Shift + wheel = sideways) | zooms around the pointer (max 1.25x per event) | unchanged (Blockly controls) |
| block toolbox / flyout | nothing (page does not zoom) | scrolls the flyout as before | nothing | – |
| text editor | font size 10–32 px in 0.5 px steps (default 15), first visible line stays in place, remembered in settings | scrolls | font size | – |
| simulator, port panel, toolbar, dialogs | nothing (page does not zoom) | scrolls where something scrolls | nothing | – |
| touch screen | blocks: Blockly's own two-finger pinch (unchanged); elsewhere no page zoom (`touch-action: pan-x pan-y` on html/body) | pan/scroll | – | – |

- `app/src/lib/zoom.ts`: pure functions `wheelZoomFactor` (exp(-deltaY/100), the inverse of
  Chromium's pinch -> wheel mapping deltaY = -100 ln scale; line/page modes x40/x125 like Blockly;
  one event limited to 1.25x so a Ctrl + mouse-wheel notch does not jump), `gestureStepFactor`
  (WebKit's cumulative `scale` -> per-event factor), `clampScale`, `quantize`, `zoomStep` (keeps
  the unrounded value between events, so a slow pinch adds up although Blockly rounds its scale to
  3 decimals; restarts from the shown value after the zoom buttons changed it);
  `bindPinchZoom(el)` (Ctrl/Cmd + wheel in the capture phase -> zoom, stopped before Blockly's
  scroll handler and the flyout; `gesturestart/change/end` -> zoom; Ctrl + wheel within 250 ms of a
  gesture event is ignored so WebKit can never zoom twice; position = event point, else last
  pointer position); `installPageZoomGuard(window)` (capture listener on the window, called in
  `main.ts`: cancels every Ctrl + wheel and every gesture event, so no part of the page can zoom).
- Blocks: `BlocksEditor.zoomBy` calls Blockly's `workspace.zoom(x, y, amount)` (keeps the point
  under the fingers fixed). `zoom.wheel` stays `false`, so Blockly's own handler only scrolls.
- Text: `TextEditor.setFontSize` sets the editor root's inline font size, asks CodeMirror for a
  full re-measure (internal `viewState.mustMeasureContent = 'refresh'`, guarded; the same thing
  CodeMirror does after web fonts load) and restores the scroll position with `scrollSnapshot()`.
  New setting `app.settings.editorFontSize` (localStorage `ev3studio.settings`, saved 0.4 s after
  the pinch stops, normalized when loaded).
- `app/index.html` viewport: `maximum-scale=1.0, user-scalable=no` (touch browsers).

Decisions:
- `tauri.conf.json` is unchanged. Tauri's `zoomHotkeysEnabled` defaults to `false`; in wry 0.58.2
  (read in the cargo registry) that sets WebView2 `IsZoomControlEnabled(false)` and
  `IsPinchZoomEnabled(false)` on Windows, and on macOS wry never calls
  `setAllowsMagnification`, so WKWebView does not magnify the page by itself. Editing the config
  would also have restarted the owner's running `tauri dev`. The JS guard covers the browser build
  and both webviews in any case.
- Pinch over the Blockly toolbox/flyout is ignored rather than zooming the workspace around a point
  outside it.
- Text editor pinch changes the font size (not ignored), because it is the useful reading of the gesture there.

| check (this job) | result |
|---|---|
| `PATH=/opt/homebrew/opt/openjdk/bin:$PATH cargo test --workspace` | **238 passed, 0 failed, 1 ignored** (no Rust change) |
| `cargo clippy --workspace --all-targets` | no warnings |
| `npm run check` | 0 errors, 0 warnings |
| `npm run test` | **86 passed** in 12 files (+22 in `tests/zoom.test.ts`) |
| `npm run build` | ok (JS 1.41 MB / 417 KB gzip, WASM 2.09 MB / 664 KB gzip) |
| `npx playwright test` | not run (owner's preference) |

Testing levels:
- **Tested by unit tests** (`tests/zoom.test.ts`, jsdom): factor math (Chromium pinch inverse,
  proportionality, per-event limit, delta modes, Ctrl/Cmd), gesture factors, clamping/rounding and
  accumulation of tiny steps, the page guard (Ctrl + wheel and gesture events cancelled, plain wheel
  not, also when a region stops propagation), `bindPinchZoom` (zoom at the pointer, event hidden
  from the region, scrolling untouched, WebKit gesture sequence, no double zoom from a Ctrl + wheel
  during a gesture, fallback position, ignored targets, unbind), CodeMirror font size by Ctrl + wheel
  (slow pinch adds up, stops at the minimum, plain wheel leaves it alone).
- **Not tested here** (no real trackpad events in tests; the app was not launched, Playwright not
  run): `BlocksEditor.zoomBy` against a real SVG (jsdom has no SVG matrices) and the anchor point
  staying under the fingers.

Please check by hand:
1. Desktop app on the MacBook (WKWebView): pinch on blocks zooms smoothly around the pointer and
   stops at 30 % / 200 %; two-finger slide pans in both directions; pinch on the text changes the
   font size; pinch on the simulator, toolbar and port panel does nothing; the window never zooms
   as a whole. Open question: whether WKWebView's gesture events carry `clientX/clientY` (if not,
   the last pointer position is used, which should be the same place).
2. Browser build in Chrome and Safari on the MacBook: the same; Ctrl + mouse wheel zooms blocks
   in steps of at most 1.25x; the zoom +/-/reset buttons still work after pinching.
3. Windows (WebView2, precision touchpad): pinch zooms the blocks and never the window.
4. Text editor: the font size chosen by pinching is still there after restarting the app.

## Job: emoji replaced by icons (after Stage B)
Owner's request: 把所有使用 emoji 的地方改成使用 icon (`docs/stages/job-icons.md`).
- Found by a script over every tracked file (code point ranges: arrows, misc technical, geometric
  shapes, misc symbols, dingbats, symbols & arrows, U+1F000–1FAFF, VS16, ZWJ). Hits outside docs
  were only in `app/src` (9 components, `examples.ts`, `blockly/editor.ts`, 3 i18n tables) and
  one Rust table entry (`EV3_UNSUPPORTED` in ev3-blocks). None in `app/index.html`, ev3-ir
  messages, the Tauri crate (its errors are codes translated by `i18n/desktop.ts`) or README.
- Icons: **Lucide** via `@lucide/svelte` 1.85 (ISC), one import per icon (verified: the
  production bundle contains exactly the 35 icons used), `currentColor`, 16 px in the toolbar and
  for icon-only buttons, 14 px inline (larger only for the "connected" heading 18 px, the brick pad 18 px and the example cards 34 px), `aria-hidden="true"`; buttons keep their text label, icon-only buttons have
  `aria-label` + tooltip.
- i18n strings are plain text now (`diag.none` "沒有問題", `sim.statusHelp`, `sim.stopHelp`,
  `sim.idleHint`, `sim.motor.pending`, `desktop.hint_wifi` "主機設定 > WiFi"); new keys
  `diag.sev_error/sev_warning` (accessible name of the severity icon) and
  `diag.item_error/item_warning` (prefix of the Blockly warning bubble, was an emoji).
- Unsupported EV3-G block: label is plain text; a Lucide warning triangle is drawn in front of it
  as a Blockly `FieldImage` (SVG data URI from Lucide's path data, not serialized).
- Docs: emoji in STATUS.md and `docs/stages/stageB.md` replaced by words. Arrows (→ ⇄) and the
  ⌘ key name in prose docs and Rust comments were kept (out of scope by the job description).
  `docs/stages/job-icons.md` itself lists the old emoji on purpose and is unchanged.
- Tests that fail on any emoji: `app/tests/no-emoji.test.ts` (every `app/src/**/*.svelte|ts`
  file, `app/index.html`, every i18n entry in both languages, the `MESSAGES` tables of
  `crates/ev3-ir/src/i18n.rs` and `crates/ev3-blocks/src/catalog.rs`, and the block catalog
  returned by the WASM core – this last one failed against the old WASM build, as intended);
  Rust: `ev3-ir` `messages_are_plain_text_without_emoji` + `find_emoji_detects_symbols_but_not_text`,
  `ev3-blocks` `catalog_strings_have_no_emoji` (walks the whole catalog JSON). Shared ranges:
  `ev3_ir::i18n::EMOJI_RANGES` (the TS test keeps a copy). Nothing is allow-listed.

| check (this job) | result |
|---|---|
| `PATH=/opt/homebrew/opt/openjdk/bin:$PATH cargo test --workspace` | **238 passed, 0 failed, 1 ignored** (+3) |
| `cargo clippy --workspace --all-targets` | no warnings |
| `npm run check` | 0 errors, 0 warnings |
| `npm run test` | **64 passed** in 11 files (+5 no-emoji, +1 unsupported block icon) |
| `npm run build` | ok (JS 1.40 MB / 416 KB gzip, WASM 2.09 MB / 664 KB gzip) |
| `npx playwright test` | **2 passed** (no selector used emoji text; none changed) |

Icon per toolbar button: 新增 file-plus · 開啟 folder-open · 儲存 save · 範例 book-open ·
復原 undo-2 · 重做 redo-2 · 積木/文字/並排 blocks/code/columns-2 · 匯出 .ev3 package ·
編譯 .rbf binary · 存到 SD 卡 card-sim (Lucide has no SD-card icon; card-sim has the same
cut-corner card shape) · 連線主機 plug (connected: plug-zap, green) · 下載並執行 download ·
模擬 play · 停止 square · 設定 settings. Elsewhere: dialog close x; brick dialog usb / wifi /
bluetooth (serial), search (scan), circle-check (connected), square (stop program),
triangle-alert / octagon-x (warnings / errors); problems panel circle-check (no problems),
octagon-x / triangle-alert (severity), chevron-down/up (toggle); simulator status play / pause /
square / circle-check / triangle-alert, stop square; brick pad chevron-up/left/right/down;
motor "turned by hand" hand; example cards hand (hello), cog (motor_touch), gamepad-2 (dino –
Lucide has no dinosaur), fish (fishing).

Checked by screenshot of the production build in headless chromium (toolbar, examples dialog,
running simulator). **Please check by hand**: icon look and alignment in the desktop app
(macOS WebKit, Windows WebView2) and at narrow window widths.

## Stage B – measured at the final Stage B commit
| check | result |
|---|---|
| `PATH=/opt/homebrew/opt/openjdk/bin:$PATH cargo test --workspace` | **235 passed, 0 failed, 1 ignored** (Stage A: 186; new: ev3-blocks 18, ev3-wasm 8, ev3-studio-app 18, ev3-vm font tests 5) |
| `cargo clippy --workspace --all-targets` (incl. the Tauri crate) | no warnings |
| `cd app && npm run check` (svelte-check) | 0 errors, 0 warnings |
| `npm run test` (vitest) | **58 passed** in 10 files (core WASM API, history, i18n completeness, editor helpers, block catalog/port defaults, incremental block patcher (jsdom + Blockly), simulator logic/controller/sound/WASM) |
| `npm run build` | ok (`dist/`: JS 1.38 MB / 408 KB gzip, WASM 2.09 MB / 664 KB gzip) |
| `npx playwright test` (headless chromium, dev server and production preview) | **2 passed** (see "Playwright" below) |
| `npm run tauri build -- --debug --bundles app` | ok in 25 s (incremental): **`target/debug/bundle/macos/EV3 Studio.app`** (35.8 MB). Not launched. |

### Performance (headless chromium 159, production build via `vite preview`, MacBook shared with other work, load average ≈ 11)
| target | measured | |
|---|---|---|
| app start < 2 s | **252–254 ms** warm, 573 ms first (cold) load – navigation start → first program shown | met (browser; the desktop app was not started) |
| open fishing.ev3s < 300 ms | **228–280 ms** (parse + check + 405 blocks created and rendered) | met (close to the limit) |
| block ⇄ text switch < 100 ms | blocks → text **0.1 ms**; text → blocks unchanged **0.1 ms**; text → blocks after an edit **7–12 ms** (incremental update; a full rebuild of fishing takes 58–67 ms) | met |
| compile < 50 ms | fishing **0.3–3.8 ms** (WASM call) | met |
| simulator real time, LCD 10 fps | over 5 s of the fishing game: virtual/wall **1.00**, LCD pushes **9.5–10.5 /s**, 0 clamped frames | met |
| UI 60 fps | **not measurable headless here**: chromium delivers only 8–18 animation frames/s even on a blank page on this machine. Main-thread work while the game runs: **3.0 ms per frame** (script 0.8 ms, VM step 0.2 ms; 6.5 % busy) – a 60 fps frame has 16.7 ms. | not verified, check by hand |

### What works (browser build and desktop build share the same frontend + WASM core)
- **Layout**: toolbar; left Blockly toolbox (動作 感測 控制 運算 變數 螢幕 聲音 我的積木); centre Blocks | Text | Split; problems list; right simulator (original EV3-like brick drawing, LCD with crisp integer scaling, 6 buttons, status light) and port panel.
- **Blocks** (Blockly 13, zelos renderer, own theme): 72 block types covering every IR construct, sentences in zh-Hant/English ("大型 馬達 B 以 50 % 功率轉 1 圈 然後 煞車"), port/unit drop-downs, inline number fields, hover help, red badge + red outline on blocks with errors, Variables flyout (create number/text/true-false/list variables via an in-app dialog; get/set/change/list blocks), My Blocks flyout (define block + call blocks with parameters), renaming a variable or a block updates its uses, toolbox ports follow the port panel.
- **Text**: CodeMirror 6 with highlighting, indentation, autocomplete of the API (zh-Hant/English descriptions) plus the program's variables and blocks, errors/warnings underlined with messages.
- **Sync + undo**: the text is the source of truth; block edits → canonical text immediately; text edits → blocks when shown (incremental). One undo/redo history for both (toolbar, Ctrl/⌘+Z, Ctrl/⌘+Shift+Z, Ctrl+Y, Blockly context menu).
- **Toolbar**: 新增 / 開啟 (.ev3s + sidecar, .ev3 import) / 儲存 (canonical text + `.ev3s.layout.json`; browser: File System Access API or download, layout in localStorage) / 範例 / 匯出 .ev3 / 編譯 .rbf / 存到 SD 卡 (browser: folder picker where supported, else download) / 連線主機 + 下載並執行 (desktop; the browser shows "需要桌面版") / 模擬 / 停止 / settings. Shortcuts: Ctrl/⌘+O, S, Shift+S, E, B, N (Ctrl+Alt+N in browsers), F5, Shift+F5, F6.
- **Simulator**: the compiled `.rbf` runs in ev3-vm (WASM, UI thread, requestAnimationFrame, advance clamped to 100 ms per frame, paused in hidden tabs); LCD redrawn only on a VM push; tones via WebAudio; brick buttons by pointer and keyboard; port panel: motor dials (drag = turn the shaft by hand; show position and the program's power), touch press-and-hold + latch, colour picker + reflected/ambient sliders, ultrasonic/IR sliders, gyro dial. Mouse and touch (pointer events).
- **Fonts**: original pixel fonts drawn for EV3 Studio in all four cell sizes (normal 8×9 hand drawn, bold 8×8 derived + hand-fixed, large 16×16 by Scale2x of the normal design, tiny 5×7); Settings → 主機字型 loads the user's real brick font BMPs (matched by file name).
- **Ports**: opening a file without a sidecar infers the devices from the program (`infer_ports`: fishing → B, C large motors, touch 1 and 2; fixed in this stage – the WASM package had been built from the stub).
- **i18n**: zh-Hant default, English in Settings; every UI string via the tables in `app/src/lib/i18n/` (completeness test), block texts from the Rust catalog, diagnostics from the Rust message table.
- **Desktop (Tauri)**: native open/save dialogs, sidecar next to the file, SD-card folder (ev3-link rules), font files, brick scan/connect/disconnect/status/download-and-run/stop over USB HID, WiFi (UDP discovery 3015 + TCP 5555), Bluetooth serial; errors shown as friendly zh-Hant texts; `EV3_STUDIO_MOCK_BRICK=1` adds a simulated brick to the scan.

### Playwright (`app/e2e/smoke.spec.ts`)
1. Open example fishing with one click → 405 blocks → text view → type a line → back to blocks: the block workspace converts back to exactly the canonical edited text → undo restores the example → split view → compile .rbf (download `fishing.rbf`) → simulate 2 s → LCD not blank (755 dark pixels on the title) → CENTER → **drag motor B dial 180° → P1's hook line grows from 0 to 59 px** → stop.
2. New program → drag "等待 1 秒" from the Control flyout under 當程式開始 → text `wait 1` → create number variable `score` with the flyout button and dialog → undo/redo → text view → English (toolbox and blocks relabelled, program unchanged) → 連線主機 shows "needs the desktop app" → save (download = canonical text) → export .ev3 → open that .ev3 again (import) → same program.

### How Hermes runs it
- Browser build: `cd app && npm install && npx playwright install chromium` (once), then `npm run dev:web` → http://localhost:5178 (builds the WASM core with wasm-pack and copies Blockly's media). Production: `npm run build && npx vite preview --port 5178`.
- Tests: `cargo test --workspace`, `cargo clippy --workspace --all-targets`; in `app/`: `npm run check`, `npm run test`, `npm run build`, `npx playwright test` (starts `npm run dev:web` itself unless something already serves 5178).
- Desktop: `cd app && npm run tauri build -- --debug --bundles app` → `target/debug/bundle/macos/EV3 Studio.app`. With a simulated brick: `EV3_STUDIO_MOCK_BRICK=1 "target/debug/bundle/macos/EV3 Studio.app/Contents/MacOS/ev3-studio-app"`. Windows: `npm run tauri build` (nsis + msi targets; never built here).

### Please check by hand
1. Desktop app: starts (time it, target < 2 s), all toolbar buttons, native open/save dialogs, sidecar written next to the `.ev3s`, reopening restores block positions and ports.
2. UI smoothness at 60 fps in a real browser window and in the desktop app while the fishing game runs (Chrome DevTools → Rendering → Frame rendering stats).
3. Brick connection on macOS and Windows: USB, WiFi, Bluetooth serial → 下載並執行 runs `hello`/`fishing` on the brick; brick status/battery shown; error texts understandable. (Only tested against the mock brick.)
4. 存到 SD 卡 with a real card: the program appears in the brick menu under SD_Card/<name>.
5. Touch screen (tablet/touch laptop): dragging blocks, motor dials, touch sensor button, sliders.
6. Classmates' first-use test: can they build "馬達 B 轉 1 圈 → 等待 → 顯示文字" in minutes? Are the block sentences clear?
7. Settings → 主機字型 with the real brick BMPs: simulator text identical to the brick.
8. Windows build and WebView2 (WASM, CSP, fonts of the UI).

### Testing levels (Stage B)
- **Tested by unit/integration tests**: IR ⇄ blocks round trips (examples + every construct), catalog completeness, WASM API (check, format, text ⇄ blocks identity for the examples, compile, export/import, ports, simulator), incremental block patcher on 13 edit scenarios incl. unrelated programs (Blockly headless in jsdom), port defaults, history, i18n completeness, simulator controller (fake Sim) and sound scheduling, Tauri command layer against the mock brick and temp files.
- **Tested in a real (headless) browser**: the two Playwright flows above, on the dev server and on the production build.
- **Tested against LEGO assembler / firmware**: nothing new in Stage B (the GUI uses the Stage A compiler and VM unchanged; ev3-vm only gained `font_bmps` and new fallback fonts).
- **Untested**: the desktop window itself (built, never launched), real brick connection and SD card, Windows, touch devices, real EV3-G opening GUI-exported `.ev3` files (same exporter as Stage A), UI frame rate in a non-throttled browser.

### Stage B decisions
- WASM core also inside Tauri (one code path; Tauri only for native I/O); the simulator runs on the UI thread.
- Variables in blocks are referenced by name (own dropdown field), not Blockly's variable model; declarations are blocks in a "變數" stack (start values must round-trip).
- Text is the source of truth; blocks are rebuilt (incrementally) from the IR; positions of top-level stacks live in the sidecar (`{version, ports, layout}`); in the browser the sidecar goes to localStorage keyed by file name; current work is autosaved to localStorage.
- Browser dialogs (prompt/confirm) are in-page (`lib/dialog.ts`), because desktop webviews do not reliably support `window.prompt`.
- Brick program/project name = file name reduced to `[A-Za-z0-9_-]`, ≤ 31 chars (ev3-link rules).
- The Tauri crate is a member of the root workspace (one Cargo.lock / target dir); it builds without `app/dist` (`generate_context!` only embeds assets in release/custom-protocol builds).
- Process note: the three parts (blocks, simulator, desktop) were first built by background sub-agents that stopped when the previous session ended; their files were inspected and finished in the foreground: the Blockly frontend (`app/src/lib/blockly/*`, `BlocksEditor.svelte`), `platform/tauri.ts` and `BrickDialog.svelte` were written then; failing tests in ev3-blocks (zero-span lookup, port inference order, message placeholders, test premises) and the Tauri crate (Windows path font matching, mock path assertion) were fixed.

### Stage B limitations
- Loose blocks (not under a hat) are not part of the program; they are dropped when the blocks are rebuilt from text (undo, text edit).
- Undo restores program text + stack positions, not the exact arrangement of loose blocks or the scroll position.
- Block comments on ordinary statements are not kept (warning); use the 註解 block.
- The browser cannot connect to a brick (WebUSB/WebHID not used); the browser keeps the sidecar in localStorage instead of a file.
- UI frame rate could not be measured in this headless environment.

# Stage A (Rust core)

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
| `ev3-blocks` (Stage B) | block catalog, IR ⇄ Blockly JSON, span → node, port inference | 18 unit |
| `ev3-wasm` (Stage B) | WASM core for the GUI | 8 unit |
| `app/src-tauri` (Stage B) | desktop shell | 18 unit |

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
