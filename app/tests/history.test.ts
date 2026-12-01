import { describe, expect, it } from 'vitest';
import { History } from '../src/lib/history';

const L = { stacks: {} };
describe('unified undo history', () => {
  it('undoes and redoes text snapshots', () => {
    const h = new History({ text: 'a', layout: L });
    expect(h.commit({ text: 'b', layout: L })).toBe(true);
    expect(h.commit({ text: 'b', layout: { stacks: { main: { x: 1, y: 2 } } } })).toBe(false);
    h.commit({ text: 'c', layout: L });
    expect(h.undo()?.text).toBe('b');
    expect(h.head.layout.stacks.main).toEqual({ x: 1, y: 2 });
    expect(h.undo()?.text).toBe('a');
    expect(h.undo()).toBeNull();
    expect(h.redo()?.text).toBe('b');
    h.commit({ text: 'd', layout: L });
    expect(h.canRedo).toBe(false);
    expect(h.undo()?.text).toBe('b');
  });
  it('limits the stack and resets', () => {
    const h = new History({ text: '0', layout: L }, 3);
    for (let i = 1; i <= 5; i++) h.commit({ text: String(i), layout: L });
    let n = 0;
    while (h.undo()) n++;
    expect(n).toBe(3);
    h.reset({ text: 'x', layout: L });
    expect(h.canUndo || h.canRedo).toBe(false);
  });
});
