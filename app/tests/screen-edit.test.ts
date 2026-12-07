import { describe, expect, it } from 'vitest';
import { textBox } from '../src/lib/screenEdit.svelte';

describe('textBox (size of a screen text for the drag overlay)', () => {
  it('uses the brick font cell for ASCII', () => {
    expect(textBox('Score: 12', 0)).toEqual([72, 9]);
    expect(textBox('Hi', 2)).toEqual([32, 16]);
    expect(textBox('', 1)).toEqual([8, 8]);
  });
  it('counts 12 px per Chinese character (24 with the large font)', () => {
    expect(textBox('釣魚', 0)).toEqual([24, 12]);
    expect(textBox('分數 7', 1)).toEqual([40, 12]);
    expect(textBox('釣魚 DX', 2)).toEqual([96, 24]);
  });
});
