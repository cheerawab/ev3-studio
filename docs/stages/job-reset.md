# Small job – "重設狀態" (reset simulator state) button

Owner's request: 再新增一個重設狀態按鈕 可以重設馬達跟一些感測器狀態.

READ FIRST: CLAUDE.md, STATUS.md (simulator + port panel parts).

Do:
1. Add a "重設狀態" / "Reset state" button (Lucide icon, e.g. rotate-ccw, with tooltip) to the simulator panel (near the brick / port panel header). It resets the simulated hardware to its start state:
   - motors: tacho/rotation count 0, speed 0, power 0, dial back to 0°, any "hand-turned" offset cleared;
   - sensors: touch released (also clears a latched touch), colour/reflected/ambient back to defaults, ultrasonic/IR distance default, gyro angle 0 and rate 0;
   - brick buttons released, status light default;
   - virtual timers? -> only if the program is stopped (see 2).
2. Behaviour while a program is running: reset the hardware state only (program keeps running, like picking the robot up and putting it back). While stopped: also clear the LCD to the idle screen. Document the choice in STATUS.md.
3. Per-port small reset (optional, if cheap): a small reset icon on each motor dial / sensor control in the port panel.
4. Keyboard shortcut (e.g. Ctrl/⌘+Shift+R) if it does not clash; i18n zh-Hant/en strings (no emoji).
5. Implement the hardware reset in ev3-vm (a `reset_devices()` API, exposed through ev3-wasm) with Rust unit tests; frontend vitest for the controller wiring. Run cargo test --workspace, cargo clippy --workspace --all-targets, and in app/: npm run check, npm run test, npm run build. Do NOT run Playwright. Do NOT launch or kill the app (`npm run tauri dev` is running with live reload; the owner is looking at it – if you change Rust/WASM, rebuild the wasm package with the existing npm script so the running app picks it up).
6. No background sub-agents; do not end your turn before done. `git status` clean, commit ("Simulator reset-state button" + Co-authored-by trailer), stop. Final message: what is reset, where the button is, shortcut.
