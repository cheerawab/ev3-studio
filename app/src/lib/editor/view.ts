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

export interface TextEditorOptions {
  onChange(text: string): void;
  onUndo(): void;
  onRedo(): void;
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
  '&': { height: '100%', fontSize: '15px', backgroundColor: '#fff' },
  '.cm-scroller': { fontFamily: "ui-monospace, 'SF Mono', Menlo, Consolas, 'Noto Sans Mono CJK TC', monospace", lineHeight: '1.55' },
  '.cm-gutters': { backgroundColor: '#f6f8fb', borderRight: '1px solid #e3e8ef', color: '#9aa5b1' },
  '.cm-activeLine': { backgroundColor: '#fff8e6' },
  '.cm-activeLineGutter': { backgroundColor: '#ffefc7' },
  '.cm-tooltip-autocomplete ul li': { padding: '2px 8px' },
  '.cm-completionDetail': { marginLeft: '1em', color: '#637083', fontStyle: 'normal' },
});

export class TextEditor {
  readonly view: EditorView;
  private programmatic = false;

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
    this.view.destroy();
  }
}
