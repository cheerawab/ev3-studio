import { describe, expect, it } from 'vitest';
import { minimalChange, toCmDiagnostics } from '../src/lib/editor/view';
import { labelOf, programNames } from '../src/lib/editor/completions';

describe('text editor helpers', () => {
  it('computes minimal changes', () => {
    expect(minimalChange('abc', 'abc')).toBeNull();
    expect(minimalChange('hello world', 'hello brave world')).toEqual({ from: 6, to: 6, insert: 'brave ' });
    expect(minimalChange('aXc', 'aYc')).toEqual({ from: 1, to: 2, insert: 'Y' });
    const a = 'x = 1\n';
    const b = 'x = 12\n';
    const ch = minimalChange(a, b)!;
    expect(a.slice(0, ch.from) + ch.insert + a.slice(ch.to)).toBe(b);
  });
  it('maps UTF-8 spans to string offsets', () => {
    const text = 'screen.text("你好", 0, 0)\nwait x\n';
    const enc = new TextEncoder();
    const start = enc.encode('screen.text("你好", 0, 0)\nwait ').length;
    const d = toCmDiagnostics(text, [{ severity: 'error', key: 'k', message: 'm', line: 2, col: 6, start, end: start + 1 }]);
    expect(text.slice(d[0].from, d[0].to)).toBe('x');
  });
  it('lists completion labels and program names', () => {
    expect(labelOf('motor.${B}.on(${50})')).toBe('motor.B.on(50)');
    expect(programNames('var a = 1\nvar bb = "x"\ndef show(n):\n    pass\n')).toEqual({ vars: ['a', 'bb'], defs: ['show'] });
  });
});
