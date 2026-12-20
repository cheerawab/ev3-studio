// Document controller: keeps the block editor, the text editor and app.source in sync, owns
// the unified undo/redo history, diagnostics and the performance numbers.
//
// Source of truth = app.source (text). Block edits -> blocks_to_text -> app.source (canonical).
// Text edits -> app.source; the blocks are rebuilt (text_to_blocks) when they become visible
// (mode switch, split view after a pause) and the text parses.
import { app } from './state.svelte';
import { core } from './core';
import { History, type Snapshot } from './history';
import { t } from './i18n';
import type { BlocksDoc, Diag, Lang, Layout, Ports, EditorMode } from './types';

/** What the shell needs from the block editor (BlocksEditor class of the blocks part). */
export interface BlocksEditorLike {
  load(doc: BlocksDoc, incremental?: boolean): void;
  /** Scroll so the program's top-left is visible. */
  resetView(): void;
  save(): BlocksDoc;
  setDiagnostics(diags: Diag[]): void;
  setLang(lang: Lang): void;
  setPorts(ports: Ports): void;
  select(blockId: string): void;
  find(query: string): string[];
  resize(): void;
}

/** What the shell needs from the text editor. */
export interface TextEditorLike {
  setText(text: string): void;
  getText(): string;
  setDiagnostics(diags: Diag[]): void;
  goto(line: number, col: number): void;
}

export const perf = $state({
  /** ms from navigation start until the first program was shown. */
  startMs: 0,
  /** ms to open a file / example (parse + blocks rendered). */
  openMs: 0,
  /** ms of the last blocks <-> text switch. */
  switchMs: 0,
  /** ms of the last compile (WASM call). */
  compileMs: 0,
  /** ms of the last blocks -> text conversion after a block edit. */
  blocksToTextMs: 0,
});

export const docState = $state({
  canUndo: false,
  canRedo: false,
  /** The text has syntax errors, so the blocks cannot show it. */
  textBroken: false,
});

const EMPTY_LAYOUT: Layout = { stacks: {} };

let blocks: BlocksEditorLike | null = null;
let text: TextEditorLike | null = null;
/** The block workspace does not show app.source (text edited since). */
let blocksStale = true;
/** IR node id -> Blockly id for the text the blocks show (from text_to_blocks / blocks_to_text). */
let idMap: Record<string, string> = {};

export const history = new History({ text: '', layout: EMPTY_LAYOUT });

let analyzeTimer: ReturnType<typeof setTimeout> | undefined;
let commitTimer: ReturnType<typeof setTimeout> | undefined;
let splitTimer: ReturnType<typeof setTimeout> | undefined;

function updateHistoryState(): void {
  docState.canUndo = history.canUndo;
  docState.canRedo = history.canRedo;
}

function blocksVisible(): boolean {
  return app.mode !== 'text';
}

export function setDiagnostics(diags: Diag[]): void {
  app.diagnostics = diags;
  text?.setDiagnostics(diags);
  blocks?.setDiagnostics(diags.filter((d) => d.blockId));
}

/** Shows diagnostics of app.source; block ids are attached when the blocks show this text. */
export function showDiagnostics(diags: Diag[]): void {
  setDiagnostics(diags.map((d) => ({ ...d, blockId: !blocksStale && d.node !== undefined ? idMap[String(d.node)] : undefined })));
}

/** Parse + check app.source and show the diagnostics. */
export function analyzeNow(): void {
  clearTimeout(analyzeTimer);
  const r = core.check(app.source, app.lang);
  docState.textBroken = !r.parsed;
  showDiagnostics(r.diagnostics);
}

/** True while the work of the last session waits to be loaded: nothing may be written over it. */
let autosaveHeld = false;
export function holdAutosave(held: boolean): void {
  autosaveHeld = held;
}

function persist(): void {
  if (autosaveHeld) return;
  try {
    localStorage.setItem(
      'ev3studio.autosave',
      JSON.stringify({
        source: app.source,
        fileName: app.fileName,
        filePath: app.filePath,
        layout: app.layout,
        ports: app.ports,
        dirty: app.dirty,
      }),
    );
  } catch {
    /* storage full or unavailable */
  }
}

function commit(): void {
  clearTimeout(commitTimer);
  if (history.commit({ text: app.source, layout: $state.snapshot(app.layout) as Layout })) persist();
  updateHistoryState();
}

/** Rebuilds the block workspace from app.source (incrementally unless `full`). False when the text
 * has syntax errors. */
export function syncBlocksFromSource(full = false): boolean {
  // no block editor attached yet: not a syntax error; attachBlocks() syncs when it arrives
  if (!blocks) {
    blocksStale = true;
    return true;
  }
  const r = core.textToBlocks(app.source, $state.snapshot(app.layout) as Layout, app.lang);
  if (!r.doc) {
    docState.textBroken = true;
    return false;
  }
  idMap = r.idMap;
  blocks.load(r.doc, !full);
  blocksStale = false;
  docState.textBroken = false;
  setDiagnostics(r.diagnostics);
  return true;
}

// ---- editors -------------------------------------------------------------------------------

export function attachBlocks(ed: BlocksEditorLike): void {
  blocks = ed;
  ed.setPorts($state.snapshot(app.ports) as Ports);
  blocksStale = true;
  if (blocksVisible()) syncBlocksFromSource();
}

export function attachText(ed: TextEditorLike): void {
  text = ed;
  ed.setText(app.source);
  ed.setDiagnostics(app.diagnostics);
}

/** A user edit in the block editor. */
export function onBlocksChange(doc: BlocksDoc): void {
  const t0 = performance.now();
  const r = core.blocksToText(doc, app.lang);
  if (r.error) {
    app.status = r.error;
    return;
  }
  perf.blocksToTextMs = performance.now() - t0;
  if (r.text !== app.source || JSON.stringify(r.layout) !== JSON.stringify(app.layout)) app.dirty = true;
  app.source = r.text;
  app.layout = r.layout;
  idMap = r.idMap;
  blocksStale = false;
  docState.textBroken = false;
  text?.setText(r.text);
  setDiagnostics(r.diagnostics);
  commit();
}

/** A user edit in the text editor. */
export function onTextChange(src: string): void {
  app.source = src;
  app.dirty = true;
  blocksStale = true;
  clearTimeout(analyzeTimer);
  analyzeTimer = setTimeout(analyzeNow, 200);
  clearTimeout(commitTimer);
  commitTimer = setTimeout(commit, 800);
  if (app.mode === 'split') {
    clearTimeout(splitTimer);
    splitTimer = setTimeout(() => {
      if (blocksStale && syncBlocksFromSource()) blocksStale = false;
    }, 600);
  }
}

// ---- mode / load / undo ----------------------------------------------------------------------

/** Switches Blocks | Text | Split. Returns false (and stays) when the text cannot become blocks. */
export function setMode(m: EditorMode): boolean {
  if (m === app.mode) return true;
  const t0 = performance.now();
  // pending typing goes into the history first
  if (commitTimer) commit();
  if (m !== 'text' && blocksStale) {
    if (!syncBlocksFromSource() && m === 'blocks') {
      analyzeNow();
      app.status = t('msg.fix_syntax_first');
      return false;
    }
  }
  if (m !== 'blocks') text?.setText(app.source);
  app.mode = m;
  perf.switchMs = performance.now() - t0;
  return true;
}

export interface LoadOptions {
  fileName: string;
  filePath?: string | null;
  layout?: Layout | null;
  ports?: Ports | null;
}

/** Shows a new program (new / open / example). Resets the history. Returns the time in ms. */
export function loadProgram(src: string, o: LoadOptions): number {
  const t0 = performance.now();
  clearTimeout(commitTimer);
  clearTimeout(splitTimer);
  app.source = src;
  app.fileName = o.fileName;
  app.filePath = o.filePath ?? null;
  app.layout = o.layout ?? { stacks: {} };
  const ports = o.ports ?? core.inferPorts(src);
  if (ports) {
    app.ports.motors.splice(0, 4, ...ports.motors);
    app.ports.sensors.splice(0, 4, ...ports.sensors);
    blocks?.setPorts($state.snapshot(app.ports) as Ports);
  }
  app.dirty = false;
  text?.setText(src);
  blocksStale = true;
  if (blocksVisible()) {
    if (syncBlocksFromSource(true)) {
      blocks?.resetView();
    } else {
      app.mode = 'text';
      text?.setText(src);
      analyzeNow();
      app.status = t('msg.opened_as_text');
    }
  } else {
    analyzeNow();
  }
  history.reset({ text: app.source, layout: $state.snapshot(app.layout) as Layout });
  updateHistoryState();
  persist();
  const ms = performance.now() - t0;
  perf.openMs = ms;
  return ms;
}

function applySnapshot(s: Snapshot): void {
  app.source = s.text;
  app.layout = s.layout;
  app.dirty = true;
  text?.setText(s.text);
  blocksStale = true;
  if (blocksVisible() && syncBlocksFromSource()) return;
  analyzeNow();
}

export function undo(): void {
  if (commitTimer) commit();
  const s = history.undo();
  if (s) applySnapshot(s);
  updateHistoryState();
}

export function redo(): void {
  const s = history.redo();
  if (s) applySnapshot(s);
  updateHistoryState();
}

/** Re-renders language-dependent output (diagnostic messages, block labels). */
export function onLangChanged(): void {
  blocks?.setLang(app.lang);
  analyzeNow();
}

export function onPortsChanged(): void {
  blocks?.setPorts($state.snapshot(app.ports) as Ports);
  persist();
}

/** Jumps to a diagnostic: the block (blocks visible) or the text position. */
/** Blocks whose words contain `query` (empty when the blocks are not shown or out of date). */
export function findBlocks(query: string): string[] {
  return blocks && blocksVisible() && !blocksStale ? blocks.find(query) : [];
}

export function selectBlock(id: string): void {
  if (blocks && blocksVisible()) blocks.select(id);
}

export function reveal(d: Diag): void {
  if (d.blockId && blocks && blocksVisible() && !blocksStale) blocks.select(d.blockId);
  if (d.line > 0 && text && app.mode !== 'blocks') text.goto(d.line, d.col);
  else if (d.line > 0 && app.mode === 'blocks' && !d.blockId) {
    setMode('text');
    text?.goto(d.line, d.col);
  }
}

/** Puts a new program text in place of the current one (an edit made by the app, e.g. the drawing
 * pad): text, blocks, diagnostics and the undo history follow. */
export function replaceSource(src: string): void {
  if (commitTimer) commit();
  app.source = src;
  app.dirty = true;
  text?.setText(src);
  blocksStale = true;
  analyzeNow();
  if (blocksVisible()) syncBlocksFromSource(true);
  commit();
}

/** Formats the text canonically (if it parses) and returns it. */
export function canonicalSource(): string {
  const f = core.format(app.source, app.lang);
  if (f.text !== undefined && f.text !== app.source) {
    app.source = f.text;
    text?.setText(f.text);
    blocksStale = true;
    if (blocksVisible()) syncBlocksFromSource();
    commit();
  }
  return app.source;
}

/** Text of the current block workspace (blocks -> IR -> text), for tests and diagnostics. */
export function blocksText(): string | null {
  if (!blocks) return null;
  const r = core.blocksToText(blocks.save(), app.lang);
  return r.error ? null : r.text;
}

export function resizeBlocks(): void {
  blocks?.resize();
}

/** Writes the autosave now (after saving a file, before the window closes). */
export function persistAutosave(): void {
  persist();
}

export interface Autosave {
  source: string;
  fileName: string;
  filePath?: string | null;
  layout: Layout;
  ports: Ports;
  /** the program had changes that were not saved to a file */
  dirty?: boolean;
}

/** Work of the last session that was never saved to a file (null if everything was saved). */
export function restoreAutosave(): Autosave | null {
  try {
    const s = localStorage.getItem('ev3studio.autosave');
    const a = s ? (JSON.parse(s) as Autosave) : null;
    return a && a.dirty === true && a.source.trim() ? a : null;
  } catch {
    return null;
  }
}
