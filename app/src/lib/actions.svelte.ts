// Toolbar / keyboard commands of the app shell.
import { rememberProgram } from './platform/brickProgram.svelte';
import { autoConnect } from './platform/autoConnect.svelte';
import { app } from './state.svelte';
import { core } from './core';
import { t, setLang } from './i18n';
import { platform } from './platform';
import type { OpenedFile } from './platform/types';
import { sim } from './sim/controller.svelte';
import {
  loadProgram, persistAutosave, setMode, undo, redo, canonicalSource, analyzeNow, showDiagnostics, perf, onLangChanged,
} from './doc.svelte';
import type { Lang, Layout, Ports, Sidecar } from './types';
import { askConfirm } from './dialog';
import { normalizeFontSize } from './editor/view';

export const ui = $state({
  settingsOpen: false,
  brickOpen: false,
  /** the brick's detail panel (system, variables, sensor modes, files, screen) */
  brickPanel: false,
  diagnosticsOpen: true,
  toast: null as null | { text: string; kind: 'info' | 'ok' | 'error' },
  busy: '' as string,
  /** the search bar over the blocks is open */
  searchOpen: false,
  /** text of the loading card over the window ('' = none) */
  loading: '' as string,
  /** narrow screens show one of the two: the editors, or the simulator with the ports / the brick */
  phonePage: 'edit' as 'edit' | 'side',
});

let toastTimer: ReturnType<typeof setTimeout> | undefined;
export function toast(text: string, kind: 'info' | 'ok' | 'error' = 'info'): void {
  ui.toast = { text, kind };
  app.status = text;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (ui.toast = null), kind === 'error' ? 6000 : 3500);
}

/** File name without folders and extension(s). */
export function stem(name: string): string {
  return name.replace(/^.*[\\/]/, '').replace(/\.layout\.json$/i, '').replace(/\.(ev3s|ev3|rbf|txt)$/i, '');
}

/** Program/folder name accepted by the brick (ASCII letters, digits, _ and -, at most 31 chars). */
export function brickName(name: string): string {
  const s = stem(name)
    .normalize('NFKD')
    .replace(/[^A-Za-z0-9_-]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 31);
  return s || 'Program';
}

async function confirmDiscard(): Promise<boolean> {
  return !app.dirty || (await askConfirm(t('msg.discard_changes')));
}

function sidecarJson(): string {
  const s: Sidecar = { version: 1, ports: $state.snapshot(app.ports) as Ports, layout: $state.snapshot(app.layout) as Layout };
  return JSON.stringify(s, null, 2) + '\n';
}

function parseSidecar(text: string | null): Sidecar | null {
  if (!text) return null;
  try {
    const s = JSON.parse(text) as Sidecar;
    return s && typeof s === 'object' ? s : null;
  } catch {
    return null;
  }
}

/**
 * Shows the loading card with `text`, lets the window draw it, then runs `work`. Building the
 * blocks of a large program blocks the window for seconds; without the drawn card it looks hung.
 */
export async function withLoading<R>(text: string, work: () => R | Promise<R>): Promise<R> {
  ui.loading = text;
  try {
    // after the next drawn frame; a hidden window draws no frames, so never wait longer than 150 ms
    await new Promise<void>((done) => {
      if (typeof requestAnimationFrame === 'function') requestAnimationFrame(() => setTimeout(done, 0));
      setTimeout(done, 150);
    });
    return await work();
  } finally {
    ui.loading = '';
  }
}

export async function newProgram(): Promise<void> {
  if (!(await confirmDiscard())) return;
  sim.stop();
  loadProgram('', { fileName: t('file.untitled') + '.ev3s', ports: { motors: ['none', 'none', 'none', 'none'], sensors: ['none', 'none', 'none', 'none'] } });
  toast(t('msg.new_program'));
}

export async function openFile(): Promise<void> {
  if (!(await confirmDiscard())) return;
  let f;
  try {
    f = await platform.openFile();
  } catch (e) {
    toast(t('msg.open_failed', { err: String(e) }), 'error');
    return;
  }
  if (!f) return;
  sim.stop();
  await withLoading(t('msg.loading', { name: f.name }), () => openLoaded(f));
}

function openLoaded(f: OpenedFile): void {
  if (/\.ev3$/i.test(f.name)) {
    const r = core.importEv3(f.bytes);
    if (r.error || r.text === undefined) {
      toast(t('msg.import_failed', { err: r.error ?? '?' }), 'error');
      return;
    }
    const ms = loadProgram(r.text, { fileName: `${stem(f.name)}.ev3s` });
    toast(t('msg.imported', { name: f.name, n: r.warnings.length, ms: ms.toFixed(0) }), r.warnings.length ? 'info' : 'ok');
    if (r.warnings.length) console.warn('EV3-G import warnings', r.warnings);
    return;
  }
  const text = new TextDecoder('utf-8').decode(f.bytes).replace(/^﻿/, '').replace(/\r\n/g, '\n');
  const side = parseSidecar(f.sidecar);
  const ms = loadProgram(text, { fileName: f.name, filePath: f.path, layout: side?.layout ?? null, ports: side?.ports ?? null });
  toast(t('msg.opened', { name: f.name, ms: ms.toFixed(0) }), 'ok');
}

export async function save(saveAs = false): Promise<void> {
  const text = canonicalSource();
  try {
    const r = await platform.saveText(app.fileName, app.filePath, text, sidecarJson(), saveAs);
    if (!r) return;
    app.fileName = r.name;
    app.filePath = r.path;
    app.dirty = false;
    persistAutosave(); // saved: nothing to restore next time
    toast(t('msg.saved', { name: r.name }), 'ok');
  } catch (e) {
    toast(t('msg.save_failed', { err: String(e) }), 'error');
  }
}

/** Compiles app.source; shows errors. Returns the .rbf bytes or null. */
export function compileNow(): Uint8Array | null {
  const r = core.compile(app.source, app.lang);
  perf.compileMs = r.ms;
  if (!r.ok || !r.rbf) {
    showDiagnostics(r.diagnostics);
    ui.diagnosticsOpen = true;
    toast(t('msg.compile_errors', { n: r.diagnostics.filter((d) => d.severity === 'error').length }), 'error');
    return null;
  }
  lastGlobals = r.globals;
  return r.rbf;
}

/** Variables of the program compileNow() made last (for the brick's variable view). */
let lastGlobals: import('./core').GlobalSymbol[] = [];

export async function compileRbf(): Promise<void> {
  const rbf = compileNow();
  if (!rbf) return;
  const name = `${brickName(app.fileName)}.rbf`;
  try {
    const p = await platform.saveBinary(name, rbf, 'rbf');
    if (p) toast(t('msg.compiled', { name: p, bytes: rbf.length, ms: perf.compileMs.toFixed(1) }), 'ok');
  } catch (e) {
    toast(t('msg.save_failed', { err: String(e) }), 'error');
  }
}

export async function exportEv3(): Promise<void> {
  const title = stem(app.fileName) || 'Project';
  const r = core.exportEv3(app.source, title, app.lang);
  if (!r.ok || !r.bytes) {
    if (r.diagnostics.some((d) => d.severity === 'error')) {
      analyzeNow();
      ui.diagnosticsOpen = true;
    }
    toast(t('msg.export_failed', { err: r.error ?? t('msg.has_errors') }), 'error');
    return;
  }
  try {
    const p = await platform.saveBinary(`${brickName(app.fileName)}.ev3`, r.bytes, 'ev3');
    if (!p) return;
    // Chinese text does not survive the export: say so here, not only in the console
    const noGlyphs = r.warnings.some((w) => w.startsWith('ev3g.text_glyphs')) ? ' ' + t('msg.export_no_glyphs') : '';
    const warn = noGlyphs + (r.warnings.length ? ' ' + t('msg.export_warnings', { n: r.warnings.length }) : '');
    toast(t('msg.exported', { name: p, blocks: r.blockCount }) + warn, r.warnings.length ? 'info' : 'ok');
    if (r.warnings.length) console.warn('EV3-G export warnings', r.warnings);
  } catch (e) {
    toast(t('msg.save_failed', { err: String(e) }), 'error');
  }
}

export async function saveToSd(): Promise<void> {
  const rbf = compileNow();
  if (!rbf) return;
  const name = brickName(app.fileName);
  try {
    const p = await platform.saveToSdFolder(name, name, rbf);
    if (p) toast(t('msg.saved_sd', { path: p }), 'ok');
  } catch (e) {
    toast(t('msg.save_failed', { err: String(e) }), 'error');
  }
}

export function connectBrick(): void {
  if (!platform.brick) {
    toast(t('msg.needs_desktop'), 'info');
    return;
  }
  ui.brickOpen = true;
}

/** Compiles and puts the program on the brick; `run` also starts it (and stops the one running there first). */
async function download(run: boolean): Promise<void> {
  const brick = platform.brick;
  if (!brick) {
    toast(t('msg.needs_desktop'), 'info');
    return;
  }
  const rbf = compileNow();
  if (!rbf) return;
  const st = await brick.status().catch(() => ({ connected: false }));
  if (!st.connected) {
    // exactly one EV3 around: connect to it and go on
    ui.busy = t('desktop.auto_searching');
    const found = await autoConnect(brick);
    ui.busy = '';
    if (!found) {
      ui.brickOpen = true;
      toast(t('msg.connect_first'), 'info');
      return;
    }
  }
  const name = brickName(app.fileName);
  ui.busy = t('msg.downloading');
  try {
    const path = await brick.downloadAndRun(name, name, rbf, run);
    rememberProgram(path, name, lastGlobals);
    toast(t(run ? 'msg.downloaded' : 'msg.downloaded_only', { path }), 'ok');
  } catch (e) {
    toast(t('msg.download_failed', { err: String(e) }), 'error');
  } finally {
    ui.busy = '';
  }
}

export function downloadAndRun(): Promise<void> {
  return download(true);
}

/** Download without starting: the program is then started from the brick's menu. */
export function downloadOnly(): Promise<void> {
  return download(false);
}

export function simulate(): void {
  const rbf = compileNow();
  if (!rbf) return;
  sim.start(rbf, brickName(app.fileName));
  ui.phonePage = 'side';
  toast(t('msg.sim_started', { ms: perf.compileMs.toFixed(1) }), 'ok');
}

export function stopSim(): void {
  sim.stop();
}

/** "Reset state" button / Ctrl+Shift+R: simulated hardware back to its start state (see SimController.resetState). */
export function resetSim(): void {
  const running = sim.running;
  sim.resetState();
  toast(t(running ? 'sim.resetDoneRunning' : 'sim.resetDone'));
}

export { undo, redo, setMode };

export function changeLang(l: Lang): void {
  app.lang = l;
  setLang(l);
  document.documentElement.lang = l;
  app.status = '';
  onLangChanged();
  saveSettings();
}

// ---- settings persistence ------------------------------------------------------------------

function b64(u: Uint8Array): string {
  let s = '';
  for (let i = 0; i < u.length; i += 0x8000) s += String.fromCharCode(...u.subarray(i, i + 0x8000));
  return btoa(s);
}
function unb64(s: string): Uint8Array {
  const bin = atob(s);
  const u = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) u[i] = bin.charCodeAt(i);
  return u;
}

let saveTimer: ReturnType<typeof setTimeout> | undefined;
/** saveSettings after a short pause (a pinch changes the font size many times a second). */
export function saveSettingsSoon(): void {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(saveSettings, 400);
}

export function saveSettings(): void {
  clearTimeout(saveTimer);
  try {
    localStorage.setItem(
      'ev3studio.settings',
      JSON.stringify({
        lang: app.lang,
        lcdScale: app.settings.lcdScale,
        sound: app.settings.sound,
        editorFontSize: app.settings.editorFontSize,
        theme: app.settings.theme,
        fonts: app.settings.fontBmps.map((f) => (f ? b64(f) : null)),
      }),
    );
  } catch {
    /* ignore */
  }
}

const darkQuery = typeof window !== 'undefined' && window.matchMedia ? window.matchMedia('(prefers-color-scheme: dark)') : null;
darkQuery?.addEventListener?.('change', () => applyTheme());

/** Applies app.settings.theme to <html data-theme> and app.dark (system = follow the OS). */
export function applyTheme(): void {
  const t = app.settings.theme;
  const dark = t === 'dark' || (t === 'system' && !!darkQuery?.matches);
  app.dark = dark;
  if (typeof document !== 'undefined') document.documentElement.dataset.theme = dark ? 'dark' : 'light';
}

/** Settings dialog: change the colour theme. */
export function changeTheme(t: import('./state.svelte').ThemeSetting): void {
  app.settings.theme = t;
  applyTheme();
  saveSettings();
}

export function loadSettings(): void {
  try {
    const s = JSON.parse(localStorage.getItem('ev3studio.settings') ?? 'null');
    if (!s) return;
    if (s.lang === 'en' || s.lang === 'zh-Hant') {
      app.lang = s.lang;
      setLang(s.lang);
      document.documentElement.lang = s.lang;
    }
    if (typeof s.lcdScale === 'number') app.settings.lcdScale = s.lcdScale;
    if (typeof s.sound === 'boolean') app.settings.sound = s.sound;
    if (s.theme === 'system' || s.theme === 'light' || s.theme === 'dark') app.settings.theme = s.theme;
    if (typeof s.editorFontSize === 'number') app.settings.editorFontSize = normalizeFontSize(s.editorFontSize);
    if (Array.isArray(s.fonts)) app.settings.fontBmps = s.fonts.map((f: string | null) => (f ? unb64(f) : null));
  } catch {
    /* ignore */
  }
}

export async function pickFonts(): Promise<void> {
  const f = await platform.pickFontFiles();
  if (!f) return;
  const n = f.filter(Boolean).length;
  if (n === 0) {
    toast(t('msg.fonts_none'), 'error');
    return;
  }
  app.settings.fontBmps = f.map((x, i) => x ?? app.settings.fontBmps[i]);
  saveSettings();
  toast(t('msg.fonts_loaded', { n }), 'ok');
}

export function clearFonts(): void {
  app.settings.fontBmps = [null, null, null, null];
  saveSettings();
}

/** At start-up: connect to the only EV3 around, quietly (nothing is shown when there is none). */
export async function autoConnectAtStart(): Promise<void> {
  const name = await autoConnect(platform.brick);
  if (name) toast(t('desktop.auto_connected', { name }), 'ok');
}
