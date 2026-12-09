import { describe, expect, it } from 'vitest';
import type { GlobalSymbol } from '../src/lib/core';
import { MAX_RANGE, decodeVariables, showList, showNumber, variableRange } from '../src/lib/platform/brickProgram.svelte';
import { mockBrick } from '../src/lib/platform/mockBrick';

const G: GlobalSymbol[] = [
  { name: 'score', ty: 'Number', offset: 8, size: 4 },
  { name: 'done', ty: 'Bool', offset: 12, size: 1 },
  { name: 'items', ty: 'NumberArray', offset: 14, size: 2 },
  { name: 'who', ty: 'Text', offset: 16, size: 64 },
];

describe('variables of the program on the brick', () => {
  it('asks only for the stretch that holds readable variables', () => {
    expect(variableRange(G)).toEqual([8, 72]);
    expect(variableRange([G[2]])).toEqual([14, 2]);
    expect(variableRange([])).toEqual([0, 0]);
    expect(variableRange([G[0], { name: 'far', ty: 'Number', offset: 90000, size: 4 }])[1]).toBe(MAX_RANGE);
  });

  it('reads numbers, truth values, text and the handle of a list', () => {
    const mem = new Uint8Array(72);
    const v = new DataView(mem.buffer);
    v.setFloat32(0, 42.5, true);
    mem[4] = 1;
    v.setUint16(6, 7, true);
    mem.set(new TextEncoder().encode('小明'), 8);
    expect(decodeVariables(G, mem, 8)).toEqual([
      { name: 'score', ty: 'Number', value: 42.5 },
      { name: 'done', ty: 'Bool', value: true },
      { name: 'items', ty: 'NumberArray', value: { handle: 7 } },
      { name: 'who', ty: 'Text', value: '小明' },
    ]);
    // memory that stops short: what lies outside is unknown, not zero
    expect(decodeVariables(G, mem.subarray(0, 6), 8).map((x) => x.value)).toEqual([42.5, true, null, null]);
    expect(showList({ length: 3, items: [1, 2.5, 3] })).toBe('[1, 2.5, 3]');
    expect(showList({ length: 40, items: [1, 2] })).toBe('[1, 2, …]');
    expect(showList({ length: 0, items: [] })).toBe('[]');
    expect([showNumber(3), showNumber(0.1 + 0.2), showNumber(-2.5), showNumber(NaN)]).toEqual(['3', '0.3', '-2.5', 'NaN']);
  });
});

describe('the pretend brick of the development page', () => {
  it('has variables only while a program runs, files that can be listed, run and deleted', async () => {
    let now = 0;
    const b = mockBrick(() => now);
    await expect(b.ports()).rejects.toThrow();
    await b.connect({ kind: 'usb', id: 'mock', name: 'EV3 Mock' });
    expect(await b.globals(0, 8)).toBeNull();
    expect((await b.ports())!.state).toMatchObject({ running: false });
    const top = await b.files('../prjs');
    expect(top.map((f) => [f.name, f.is_dir])).toEqual([
      ['Demo', true],
      ['fish_duel_dx', true],
    ]);
    const demo = await b.files('../prjs/Demo/');
    expect(demo.map((f) => f.name)).toEqual(['Demo.rbf', 'icon.rgf']);
    await b.runPath('../prjs/Demo/Demo.rbf');
    expect((await b.ports())!.state).toMatchObject({ running: true, program: 0x10 });
    now = 3000;
    expect(new DataView((await b.globals(8, 8))!.buffer).getFloat32(4, true)).toBe(6 + 3);
    expect((await b.lists([4, 5]))!.map((l) => l!.length)).toEqual([7, 8]);
    await b.stop();
    expect(await b.lists([4])).toEqual([null]);
    await b.fileDelete('../prjs/Demo/icon.rgf');
    expect((await b.files('../prjs/Demo')).length).toBe(1);
    await expect(b.runPath('../prjs/nope.rbf')).rejects.toThrow();
    await b.sensorMode(4, 1);
    expect((await b.ports())!.sensors[3].mode).toBe(1);
    expect((await b.screen())!.length).toBe(178 * 128);
    expect((await b.info()).hardware).toBe('V0.60');
  });
});
