// CodeMirror 6 text editor for .ev3s: highlighting, indentation, autocomplete, diagnostics.
// Undo/redo keys go to the app's unified history (no CodeMirror history extension).
import { EditorState, type Extension } from '@codemirror/state';
import {
  EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection,
  highlightSpecialChars, dropCursor, rectangularSelection,
} from '@codemirror/view';
import { defaultKeymap, indentWithTab } from '@codemirror/commands';
import { indentOnInput, bracketMatching, indentUnit } from '@codemirror/language';
import { autocompletion, closeBrackets, closeBracketsKeymap, completionKeymap } from '@codemirror/autocomplete';
import { lintGutter, setDiagnostics, lintKeymap, type Diagnostic as CmDiagnostic } from '@codemirror/lint';
import { ev3sLanguage, ev3sHighlight, ev3sIndent } from './language';
import { ev3sCompletions } from './completions';
import { byteToCharOffset } from '../core';
import type { Diag } from '../types';
import { bindPinchZoom, clampScale, quantize, zoomStep } from '../zoom';

export interface TextEditorOptions {
  onChange(text: string): void;
  onUndo(): void;
  onRedo(): void;
  /** Initial font size in px (default EDITOR_FONT_DEFAULT). */
  fontSize?: number;
  /** After a pinch / Ctrl(Cmd)+wheel changed the font size. */
  onFontSize?(px: number): void;
}

/** Font size of the text editor in px: default and the range reachable by pinch. */
export const EDITOR_FONT_DEFAULT = 15;
export const EDITOR_FONT_MIN = 10;
export const EDITOR_FONT_MAX = 32;
/** Font sizes are kept in half pixels. */
const FONT_PER_PX = 2;

/** A valid editor font size (rounded to 0.5 px, within the range), or the default. */
export function normalizeFontSize(px: unknown): number {
  if (typeof px !== 'number' || !Number.isFinite(px)) return EDITOR_FONT_DEFAULT;
  return quantize(clampScale(px, EDITOR_FONT_MIN, EDITOR_FONT_MAX), FONT_PER_PX);
}

/** Minimal change that turns `a` into `b` (common prefix/suffix kept, so the cursor stays put). */
export function minimalChange(a: string, b: string): { from: number; to: number; insert: string } | null {
  if (a === b) return null;
  let p = 0;
  const max = Math.min(a.length, b.length);
  while (p < max && a.charCodeAt(p) === b.charCodeAt(p)) p++;
  let s = 0;
  while (s < max - p && a.charCodeAt(a.length - 1 - s) === b.charCodeAt(b.length - 1 - s)) s++;
  return { from: p, to: a.length - s, insert: b.slice(p, b.length - s) };
}

/** Converts app diagnostics (UTF-8 byte spans) to CodeMirror diagnostics. */
export function toCmDiagnostics(text: string, diags: Diag[]): CmDiagnostic[] {
  const out: CmDiagnostic[] = [];
  for (const d of diags) {
    if (d.line <= 0) continue;
    let from = byteToCharOffset(text, d.start);
    let to = byteToCharOffset(text, Math.max(d.end, d.start));
    if (from > text.length) from = text.length;
    if (to <= from) {
      // empty span: underline to the end of the word / line
      const lineEnd = text.indexOf('\n', from);
      to = Math.min(lineEnd < 0 ? text.length : lineEnd, from + 1);
      if (to <= from && from > 0) from -= 1;
    }
    out.push({ from, to, severity: d.severity, message: d.message });
  }
  return out;
}

const theme = EditorView.theme({
  // font size: inline style on the editor root (TextEditor.setFontSize)
  '&': { height: '100%', backgroundColor: 'var(--cm-bg)', color: 'var(--text)' },
  '.cm-scroller': { fontFamily: "ui-monospace, 'SF Mono', Menlo, Consolas, 'Noto Sans Mono CJK TC', monospace", lineHeight: '1.55' },
  '.cm-gutters': { backgroundColor: 'var(--cm-gutter-bg)', borderRight: '1px solid var(--cm-gutter-border)', color: 'var(--cm-gutter-text)' },
  '.cm-activeLine': { backgroundColor: 'var(--cm-active-line)' },
  '.cm-activeLineGutter': { backgroundColor: 'var(--cm-active-gutter)' },
  '.cm-tooltip-autocomplete ul li': { padding: '2px 8px' },
  '.cm-completionDetail': { marginLeft: '1em', color: 'var(--muted)', fontStyle: 'normal' },
  '.cm-content': { caretColor: 'var(--text)' },
  '.cm-cursor, .cm-dropCursor': { borderLeftColor: 'var(--text)' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, ::selection': { backgroundColor: 'var(--cm-selection)' },
  '.cm-tooltip': { backgroundColor: 'var(--panel)', color: 'var(--text)', border: '1px solid var(--border)' },
  '.cm-tooltip-autocomplete ul li[aria-selected]': { backgroundColor: 'var(--accent-2)', color: '#fff' },
  '.cm-panels': { backgroundColor: 'var(--panel-2)', color: 'var(--text)' },
});

export class TextEditor {
  readonly view: EditorView;
  private programmatic = false;
  private fontSize = EDITOR_FONT_DEFAULT;
  /** Unrounded font size during a pinch. */
  private pinchFont: number | null = null;
  private unbindPinch: () => void;

  constructor(parent: HTMLElement, text: string, opts: TextEditorOptions) {
    const undoKeys = [
      { key: 'Mod-z', run: () => (opts.onUndo(), true), preventDefault: true },
      { key: 'Mod-Shift-z', run: () => (opts.onRedo(), true), preventDefault: true },
      { key: 'Mod-y', run: () => (opts.onRedo(), true), preventDefault: true },
    ];
    const extensions: Extension[] = [
      lineNumbers(),
      highlightActiveLineGutter(),
      highlightSpecialChars(),
      drawSelection(),
      dropCursor(),
      rectangularSelection(),
      highlightActiveLine(),
      indentOnInput(),
      bracketMatching(),
      closeBrackets(),
      indentUnit.of('    '),
      EditorState.tabSize.of(4),
      ev3sLanguage,
      ev3sHighlight,
      ev3sIndent,
      autocompletion({ override: [ev3sCompletions], icons: true }),
      lintGutter(),
      keymap.of([...undoKeys, ...closeBracketsKeymap, ...completionKeymap, ...lintKeymap, indentWithTab, ...defaultKeymap]),
      EditorView.updateListener.of((u) => {
        if (u.docChanged && !this.programmatic) opts.onChange(u.state.doc.toString());
      }),
      theme,
      EditorView.contentAttributes.of({ 'aria-label': 'program text', spellcheck: 'false', 'data-testid': 'text-editor' }),
    ];
    this.view = new EditorView({ parent, state: EditorState.create({ doc: text, extensions }) });
    this.fontSize = normalizeFontSize(opts.fontSize);
    this.view.dom.style.fontSize = `${this.fontSize}px`;
    this.unbindPinch = bindPinchZoom(this.view.dom, {
      zoom: (f) => {
        const step = zoomStep(this.pinchFont, this.fontSize, f, EDITOR_FONT_MIN, EDITOR_FONT_MAX, FONT_PER_PX);
        this.pinchFont = step.exact;
        if (this.setFontSize(step.shown)) opts.onFontSize?.(this.fontSize);
      },
    });
  }

  getFontSize(): number {
    return this.fontSize;
  }

  /** Sets the font size (px, 0.5 px steps); keeps the first visible line in place. Returns true if it changed. */
  setFontSize(px: number): boolean {
    const size = normalizeFontSize(px);
    if (size === this.fontSize) return false;
    const view = this.view;
    const snapshot = view.scrollSnapshot();
    this.fontSize = size;
    view.dom.style.fontSize = `${size}px`;
    // Line heights changed: make CodeMirror re-measure them (as it does after web fonts load).
    // Without this a size seen before would not refresh its height estimate of off-screen lines.
    const vs = (view as unknown as { viewState?: Record<string, unknown> }).viewState;
    if (vs && 'mustMeasureContent' in vs) vs.mustMeasureContent = 'refresh';
    view.dispatch({ effects: snapshot });
    return true;
  }

  getText(): string {
    return this.view.state.doc.toString();
  }

  /** Replaces the text without firing onChange (keeps cursor/scroll where the text is unchanged). */
  setText(text: string): void {
    const ch = minimalChange(this.getText(), text);
    if (!ch) return;
    this.programmatic = true;
    try {
      this.view.dispatch({ changes: ch });
    } finally {
      this.programmatic = false;
    }
  }

  setDiagnostics(diags: Diag[]): void {
    this.view.dispatch(setDiagnostics(this.view.state, toCmDiagnostics(this.getText(), diags)));
  }

  goto(line: number, col: number): void {
    const doc = this.view.state.doc;
    const l = doc.line(Math.max(1, Math.min(line, doc.lines)));
    const pos = Math.min(l.from + Math.max(0, col - 1), l.to);
    this.view.dispatch({ selection: { anchor: pos }, scrollIntoView: true });
    this.view.focus();
  }

  focus(): void {
    this.view.focus();
  }

  destroy(): void {
    this.unbindPinch();
    this.view.destroy();
  }
}
