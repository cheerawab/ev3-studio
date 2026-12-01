# Small job – trackpad pinch zoom

Owner's request: 新增可以觸控板雙指滑動放大縮小 (MacBook trackpad two-finger pinch zooms; two-finger slide should keep scrolling/panning).

READ FIRST: CLAUDE.md, STATUS.md.

Do:
1. Block workspace (Blockly): pinch on a trackpad zooms around the pointer, smoothly (proportional to the gesture, not fixed steps), clamped to sensible min/max scale; two-finger slide pans the workspace (vertical and horizontal); mouse wheel without modifiers scrolls; Ctrl/⌘ + wheel zooms. Notes: in Chromium a trackpad pinch arrives as `wheel` with `ctrlKey=true`; in the macOS WKWebView used by Tauri it may arrive as Safari `gesturestart/gesturechange/gestureend` (scale) events and may otherwise zoom the whole page – handle both, preventDefault so the page itself never zooms. Keep the zoom +/-/reset controls working.
2. Text editor (CodeMirror): pinch changes the editor font size (or is ignored) – it must never zoom the whole app page.
3. Simulator LCD / brick panel: pinch must not zoom the page (ignore it there).
4. Disable whole-page zoom by pinch in the Tauri window and the browser build (viewport / gesture handling), so only the regions above react.
5. Unit tests where practical (pure functions: wheel/gesture -> scale factor, clamping). Run cargo test --workspace, cargo clippy --workspace --all-targets, and in app/: npm run check, npm run test, npm run build. Do NOT run Playwright (owner's preference). Do NOT launch or kill the app: `npm run tauri dev` is already running with live reload and the owner is looking at it.
6. No background sub-agents; do not end your turn before done. `git status` clean, commit ("Trackpad pinch zoom" + Co-authored-by trailer), stop. Final message: what each gesture does in each area.
