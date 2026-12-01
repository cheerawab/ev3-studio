# Stage B – interfaces between the parts of the GUI

This file fixed the interfaces so the parts could be built in parallel; it now describes the
final state of Stage B. Change an interface only together with its users. Read CLAUDE.md, docs/ARCHITECTURE.md, docs/LANGUAGE.md and
docs/stages/stageB.md first.

## Who owns which files

| part | files (create/edit only these, plus your own tests) |
|---|---|
| **shell** (orchestrator) | `crates/ev3-wasm/**`, `app/package.json`, `app/vite.config.ts`, `app/index.html`, `app/src/main.ts`, `app/src/App.svelte`, `app/src/lib/state.svelte.ts`, `app/src/lib/types.ts`, `app/src/lib/core.ts`, `app/src/lib/history.ts`, `app/src/lib/doc.svelte.ts`, `app/src/lib/actions.svelte.ts`, `app/src/lib/dialog.ts`, `app/src/lib/examples.ts`, `app/src/lib/i18n/index.ts`, `app/src/lib/i18n/core.ts`, `app/src/lib/editor/**` (CodeMirror), `app/src/lib/platform/index.ts`, `app/src/lib/platform/browser.ts`, `app/src/lib/platform/types.ts`, `app/src/components/{Toolbar,TextEditor,Diagnostics,Examples,Settings,StatusBar}.svelte`, `app/e2e/**`, root `Cargo.toml`, docs, README, STATUS |
| **blocks** | `crates/ev3-blocks/**`, `app/src/lib/blockly/**`, `app/src/components/BlocksEditor.svelte`, `app/src/lib/i18n/blocks.ts`, `app/tests/blocks*.test.ts` |
| **sim** | `app/src/lib/sim/**`, `app/src/components/{Simulator,PortPanel,MotorDial}.svelte`, `app/src/components/sim/**`, `app/src/lib/i18n/sim.ts`, `app/tests/sim*.test.ts`, `app/public/brick/**` |
| **desktop** | `app/src-tauri/**`, `app/src/lib/platform/tauri.ts`, `app/src/lib/platform/brickState.svelte.ts`, `app/src/components/BrickDialog.svelte`, `app/src/lib/i18n/desktop.ts`, `crates/ev3-vm/src/font.rs` (original fallback fonts), `app/public/icon.svg` |

Shared, read-only for everybody except the shell: `app/src/lib/types.ts`, `app/src/lib/state.svelte.ts`,
`app/src/lib/i18n/index.ts`. Need a new shared field? Ask the orchestrator (or keep it in your own
module). `npm install <pkg>`: only the shell edits `package.json`; ask for packages.

## Global rules (from CLAUDE.md)
- Dev server port 5178 only. Never launch the Tauri GUI window, never open a visible browser
  (Playwright headless only, close every browser), never kill processes you did not start.
- Frugal builds: `cargo check` / `cargo test -p <crate>`; no `cargo build --release` loops. The
  WASM release build (`npm run wasm`) is fine when Rust changed.
- No network at app runtime except the user-triggered brick connection.
- MIT code only; do not copy LEGO sources, fonts, pictures or .vix files into the repo.
- All UI strings through `t('key')` (`app/src/lib/i18n`); zh-Hant first, English second. Keys
  are prefixed with the part name (`blocks.`, `sim.`, `desktop.`); add them to your part's table.
- Svelte 5 runes (`$state`, `$derived`, `$effect`, `$props`); TypeScript strict; `npm run check`
  must stay clean.
- Do not commit; the orchestrator commits.

## Shared frontend state – `app/src/lib/state.svelte.ts`
`app.lang`, `app.mode`, `app.source` (current .ev3s text), `app.diagnostics: Diag[]`,
`app.ports: Ports` (**shared**: the port panel writes it; blocks and simulator read it; mutate the
arrays in place), `app.layout`, `app.settings` (`fontBmps`, `lcdScale`, `sound`, `editorFontSize`), `app.desktop`.
Types in `app/src/lib/types.ts` (`Ports` = `{motors: [4 x 'none'|'large'|'medium'], sensors: [4 x
'none'|'touch'|'color'|'ultrasonic'|'gyro'|'infrared']}`, index 0 = A / port 1).

## Rust: `ev3-blocks` (blocks part)
Signatures in `crates/ev3-blocks/src/lib.rs` are used by `ev3-wasm`; keep them (add more freely):
- `catalog() -> serde_json::Value` – everything the frontend needs to register blocks and build
  the toolbox: categories (id, colour, names in both languages, block list), Blockly JSON block
  definitions, zh-Hant/en messages (labels, tooltips/hover help, dropdown texts, block diagnostic
  messages). The frontend registers whatever the catalog contains; only blocks with special
  behaviour need TypeScript code.
- `program_to_blocks(&Program, Option<&Layout>) -> BlocksDoc` – Blockly ids derived from IR ids.
- `blocks_to_program(&BlocksDoc) -> FromBlocks { program (ids renumbered pre-order), id_map (IR id
  -> Blockly id), diagnostics: Vec<BlockDiag>, layout }`.
- `node_at_span(&Program, Span) -> Option<BlockId>` – innermost node containing the span (used to
  put text diagnostics onto blocks).
- `infer_ports(&Program) -> Ports`.
- `block_diag_message(&BlockDiag, Lang) -> String` (to be added) – rendered message.
- Round trip requirement: for every example and every IR construct,
  `blocks_to_program(program_to_blocks(p)).program.normalized() == p.normalized()`, and the
  BlocksDoc survives a JSON round trip.
- Stack keys in `Layout`: `"vars"`, `"main"`, `"thread:<n>"`, `"def:<name>"`.

## WASM core – `crates/ev3-wasm` + `app/src/lib/core.ts` (shell part)
`import { core, initCore } from '$lib/core'` (relative import `../lib/core`). `await initCore()`
once at start (the app does it before mounting components). All functions are synchronous after
that. Diagnostics are `Diag` (types.ts) with messages already in the requested language.

```ts
core.catalog(): Catalog                       // ev3_blocks::catalog(), parsed JSON
core.check(text, lang): { ok: boolean; diagnostics: Diag[] }          // parse + check (+ node ids)
core.format(text, lang): { text?: string; diagnostics: Diag[] }
core.textToBlocks(text, layout: Layout | null, lang): { doc?: BlocksDoc; idMap: Record<string, string>; diagnostics: Diag[] }
core.blocksToText(doc: BlocksDoc, lang): { text: string; idMap: Record<number, string>;
                                            diagnostics: Diag[]; layout: Layout }
core.compile(text, lang): { rbf?: Uint8Array; diagnostics: Diag[]; ms: number }
core.exportEv3(text, title, lang): { bytes?: Uint8Array; warnings: string[]; diagnostics: Diag[]; blockCount: number }
core.importEv3(bytes, lang): { text?: string; warnings: string[]; error?: string }
core.inferPorts(text): Ports | null
core.newSim(rbf: Uint8Array, cfg: SimConfig): Sim
```

```ts
interface SimConfig {
  motorTypes: ('Large' | 'Medium')[];      // A..D (from app.ports; 'none' -> 'Large')
  programName: string;
  fontBmps?: (Uint8Array | null)[];         // app.settings.fontBmps
}
interface Sim {
  runUntil(t: number): 'running' | 'finished' | 'error';   // virtual seconds since start
  error(): string;
  time(): number;
  instructions(): number;
  lcd(): Uint8Array;           // displayed LCD (after the 10 fps push), 178*128 bytes, row-major, 1 = black
  lcdPushes(): number;         // increments when the displayed picture changed
  setButton(b: 'up' | 'enter' | 'down' | 'right' | 'left' | 'back', pressed: boolean): void;
  setSensor(port: 1 | 2 | 3 | 4, kind: SensorDevice): void;
  setSensorValue(port: 1 | 2 | 3 | 4, mode: number, value: number): void;
  setTouch(port: 1 | 2 | 3 | 4, pressed: boolean): void;
  setMotorPosition(port: 0 | 1 | 2 | 3, degrees: number): void;   // turn the shaft by hand (absolute)
  holdMotor(port: 0 | 1 | 2 | 3, held: boolean): void;            // physics does not move it while held
  resetDevices(): void;                // "reset state": motors/sensors/buttons/LED to start state, program keeps running
  resetMotor(port: 0 | 1 | 2 | 3): void;
  resetSensor(port: 1 | 2 | 3 | 4): void;
  motors(): Float64Array;      // 4 x [degrees, speed deg/s, power %, running 0/1, busy 0/1]
  led(): number;               // firmware LED pattern: 0 off, 1 green, 2 red, 3 orange, 4-6 flash g/r/o, 7-9 pulse g/r/o
  soundCount(): number;
  soundEvents(from: number): { time: number; kind: 'Tone' | 'File' | 'RepeatFile' | 'Break'; frequency: number; duration_ms: number; volume: number }[];
  free(): void;
}
```
Sensor modes (ev3-vm README): touch 0 = pressed; colour 0 reflected %, 1 ambient %, 2 colour 0..7;
ultrasonic 0 cm, 1 inch; gyro 0 angle (physical; the program sees it relative to the last mode
change), 1 rate deg/s; infrared 0 proximity 0..100. Motor `degrees` is the absolute shaft angle.

## Block editor – `app/src/lib/blockly/editor.ts` (blocks part)
```ts
export interface BlocksEditorOptions {
  catalog: unknown; lang: Lang; ports: Ports;
  onChange(doc: BlocksDoc): void;  // after a user edit that may change the program (debounced ~100 ms); never after load()
  onUndo(): void; onRedo(): void;  // Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z, Ctrl+Y inside Blockly (Blockly's own undo stack is not used)
}
export class BlocksEditor {
  constructor(el: HTMLElement, opts: BlocksEditorOptions);
  load(doc: BlocksDoc, incremental?: boolean): void;  // show doc; incremental = replace only changed subtrees (lib/blockly/patch.ts)
  resetView(): void;                // scroll to the program's top-left (after opening a file)
  save(): BlocksDoc;
  setDiagnostics(diags: Diag[]): void;  // diags with blockId -> red badge on that block + message on hover
  setLang(lang: Lang): void;        // relabel blocks + toolbox
  setPorts(ports: Ports): void;     // default ports of blocks in the toolbox
  select(blockId: string): void;    // scroll into view + select
  resize(): void;
  dispose(): void;
}
```
`app/src/components/BlocksEditor.svelte` wraps it: props `{ onReady, onChange, onUndo, onRedo }`;
the shell (`app/src/lib/doc.svelte.ts`) drives load/save/diagnostics through the editor object.
Diagnostics refer to blocks by the ids of the last loaded document (the editor translates them
after an incremental load) or, after a block edit, by the workspace ids from `blocksToText`.

## Simulator – `app/src/lib/sim/controller.svelte.ts` (sim part)
```ts
export const sim: SimController;  // status, time, error, stats, motors, sensors, start(rbf, name), stop(), …
// window.__ev3sim = sim (statistics for tests: sim.stats = {uiFps, lcdPushesPerSec, realtimeRatio, …})
```
Components: `Simulator.svelte` (brick picture: LCD canvas with crisp nearest-neighbour pixels, 6
buttons, status light, time), `PortPanel.svelte` (device per port + live controls: motor dials,
touch press-and-hold, colour picker + reflected slider, distance sliders, gyro dial; mouse and
touch via pointer events). The app places `<Simulator />` and `<PortPanel />` in the right column.
Test ids used by the Playwright smoke test: LCD canvas `data-testid="lcd"`, motor dial
`data-testid="motor-dial-B"` (A..D), brick buttons `data-testid="btn-enter"` etc.,
touch `data-testid="touch-1"`.

## Platform – `app/src/lib/platform/types.ts`
```ts
export interface OpenedFile { name: string; path: string | null; bytes: Uint8Array; sidecar: string | null }
export interface BrickInfo { kind: 'usb' | 'wifi' | 'serial'; id: string; name: string; detail?: string }
export interface BrickApi {
  scan(): Promise<BrickInfo[]>;
  connect(b: BrickInfo): Promise<{ name: string; firmware: string; battery: number }>;
  disconnect(): Promise<void>;
  status(): Promise<{ connected: boolean; name?: string }>;
  downloadAndRun(project: string, program: string, rbf: Uint8Array, run: boolean): Promise<string>;
  stop(): Promise<void>;
}
export interface Platform {
  readonly desktop: boolean;
  openFile(): Promise<OpenedFile | null>;                               // .ev3s/.ev3 (+ sidecar <file>.layout.json)
  saveText(name: string, path: string | null, text: string, sidecar: string | null, saveAs: boolean): Promise<{ name: string; path: string | null } | null>;
  saveBinary(name: string, bytes: Uint8Array, ext: 'ev3' | 'rbf'): Promise<string | null>;
  saveToSdFolder(project: string, program: string, rbf: Uint8Array): Promise<string | null>;
  pickFontFiles(): Promise<(Uint8Array | null)[] | null>;               // 4 BMPs, matched by file name (ev3_vm FONT_FILES)
  readonly brick: BrickApi | null;                                      // null in the browser
}
```
`platform/index.ts` picks `tauri.ts` (`tauriPlatform`) when `'__TAURI_INTERNALS__' in window`, else `browser.ts`.
Tauri commands: `open_file save_text save_binary save_sd_folder pick_font_files brick_scan
brick_connect brick_disconnect brick_status brick_download_and_run brick_stop`; errors are
`{code, detail}` and are shown as `t('desktop.err.<code>', {detail})`.
