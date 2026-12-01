# Small job – replace every emoji with icons

Owner's request: 把所有使用 emoji 的地方改成使用 icon.

READ FIRST: CLAUDE.md, STATUS.md (Stage B section).

Do:
1. Find every emoji in the repo's user-facing surfaces: Svelte components, TS (toolbar, examples gallery cards, problems panel "沒有問題 👍", dialogs, brick dialog, settings, status bar, simulator/port panel), i18n tables (`app/src/lib/i18n/`), Rust strings that reach the UI (ev3-ir/ev3-blocks message and catalog tables, Tauri error texts), `app/index.html` title, README.md and docs. Use a script (Unicode emoji / pictograph ranges incl. ⚙ ▶ ■ ↶ ↷ ⬇ 📦 💳 🔌 etc.) to list them, not eyeballing.
2. Replace them with icons from **Lucide** (ISC licence) via `@lucide/svelte` (tree-shaken, one component per icon), consistent size (16 px in the toolbar, 14 px inline), `currentColor`, `aria-hidden="true"` with the text label kept for accessibility. Pick fitting icons (e.g. file-plus, folder-open, save, star/book-open for examples, undo-2/redo-2, blocks/code/columns-2 for the view toggle, package for export .ev3, cpu or binary for compile .rbf, sd-card, plug/usb, download, play, square, settings, check-circle for "no problems", fish/dinosaur-like or gamepad icons for the example cards). Strings in i18n tables and Rust tables must become plain text (icons belong to the components, not to the strings). Toolbar buttons that were emoji-only (↶ ↷ ⚙ and the brick buttons ▲ ◀ ▶ ▼ ▾) get icons + a tooltip/aria-label. README/docs: plain text (no icons needed).
3. Add a test that fails if any emoji appears in the i18n tables, the Rust UI string tables, or `app/src/**/*.svelte|ts` (allow-list nothing; keep arrows like → in prose docs out of scope of the test).
4. Run: cargo test --workspace, cargo clippy --workspace --all-targets, (in app/) npm run check, npm run test, npm run build, npx playwright test (update selectors that used emoji text). All must pass.
5. Do NOT start background sub-agents; never end your turn before done. Do not launch the Tauri app. `git status` clean, commit ("Replace emoji with Lucide icons" + Co-authored-by trailer), stop. Final message: list of replaced places and the icon chosen for each toolbar button.
