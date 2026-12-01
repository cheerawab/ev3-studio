// Syntax highlighting for the .ev3s text language (docs/LANGUAGE.md) as a CodeMirror stream
// language, plus Python-like indentation after a line ending in ':'.
import { StreamLanguage, type StreamParser, HighlightStyle, syntaxHighlighting, indentService } from '@codemirror/language';
import { tags } from '@lezer/highlight';

const KEYWORDS = new Set([
  'var', 'def', 'thread', 'if', 'elif', 'else', 'repeat', 'until', 'forever', 'while', 'break', 'wait',
  'stop', 'pass', 'and', 'or', 'not',
]);
const ATOMS = new Set(['True', 'False', 'true', 'false']);
export const OBJECTS = new Set([
  'motor', 'medium', 'tank', 'steer', 'screen', 'sound', 'light', 'timer', 'gyro', 'touch', 'color',
  'ultrasonic', 'infrared', 'button',
]);
export const FUNCS = new Set([
  'abs', 'sqrt', 'floor', 'ceil', 'round', 'sin', 'cos', 'tan', 'asin', 'acos', 'atan', 'ln', 'log', 'min',
  'max', 'random', 'len',
]);
const TYPES = new Set(['number', 'text', 'bool']);

interface State {
  afterDot: boolean;
}

const parser: StreamParser<State> = {
  name: 'ev3s',
  startState: () => ({ afterDot: false }),
  token(stream, state) {
    if (stream.eatSpace()) return null;
    if (stream.peek() === '#') {
      stream.skipToEnd();
      return 'comment';
    }
    const ch = stream.peek()!;
    if (ch === '"' || ch === "'") {
      stream.next();
      let esc = false;
      while (!stream.eol()) {
        const c = stream.next();
        if (esc) esc = false;
        else if (c === '\\') esc = true;
        else if (c === ch) break;
      }
      state.afterDot = false;
      return 'string';
    }
    if (stream.match(/^\d+(\.\d*)?([eE][+-]?\d+)?/) || stream.match(/^\.\d+/)) {
      state.afterDot = false;
      return 'number';
    }
    if (stream.match(/^[A-Za-z_][A-Za-z0-9_]*/)) {
      const w = stream.current();
      const wasDot = state.afterDot;
      state.afterDot = false;
      if (wasDot) {
        if (/^[ABCD]{1,2}$/.test(w)) return 'labelName';
        return 'propertyName';
      }
      if (KEYWORDS.has(w)) return 'keyword';
      if (ATOMS.has(w)) return 'atom';
      if (OBJECTS.has(w)) return 'className';
      if (FUNCS.has(w)) return 'function';
      if (TYPES.has(w)) return 'typeName';
      return 'variableName';
    }
    if (stream.match('.')) {
      state.afterDot = true;
      return 'punctuation';
    }
    if (stream.match(/^(\*\*|==|!=|<=|>=|[+\-*/%<>=])/)) {
      state.afterDot = false;
      return 'operator';
    }
    stream.next();
    state.afterDot = false;
    return 'punctuation';
  },
  languageData: { commentTokens: { line: '#' }, indentOnInput: /^\s*(elif|else)\b/ },
};

export const ev3sLanguage = StreamLanguage.define(parser);

export const ev3sHighlight = syntaxHighlighting(
  HighlightStyle.define([
    { tag: tags.keyword, color: 'var(--cm-keyword)', fontWeight: '600' },
    { tag: tags.atom, color: 'var(--cm-atom)', fontWeight: '600' },
    { tag: tags.number, color: 'var(--cm-number)' },
    { tag: tags.string, color: 'var(--cm-string)' },
    { tag: tags.comment, color: 'var(--cm-comment)', fontStyle: 'italic' },
    { tag: tags.className, color: 'var(--cm-class)', fontWeight: '600' },
    { tag: tags.function(tags.variableName), color: 'var(--cm-function)' },
    { tag: tags.propertyName, color: 'var(--cm-property)' },
    { tag: tags.labelName, color: 'var(--cm-class)', fontWeight: '700' },
    { tag: tags.typeName, color: 'var(--cm-function)' },
    { tag: tags.operator, color: 'var(--cm-operator)' },
  ]),
);

/** Indent one level (4 spaces) after a line ending in ':'; otherwise keep the previous indent. */
export const ev3sIndent = indentService.of((cx, pos) => {
  const doc = cx.state.doc;
  const line = doc.lineAt(pos);
  if (line.number === 1) return 0;
  const prev = doc.line(line.number - 1);
  const text = prev.text.replace(/#.*$/, '').trimEnd();
  const base = /^\s*/.exec(prev.text)![0].length;
  return text.endsWith(':') ? base + 4 : base;
});
