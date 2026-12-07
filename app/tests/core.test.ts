import { beforeAll, describe, expect, it } from 'vitest';
import { core, byteToCharOffset } from '../src/lib/core';
import { loadCore, example } from './setup-core';

beforeAll(loadCore);

describe('wasm core', () => {
  it('checks text with zh-Hant and English messages', () => {
    const bad = 'var a = 0\na = b + 1\n';
    const zh = core.check(bad, 'zh-Hant');
    const en = core.check(bad, 'en');
    expect(zh.ok).toBe(false);
    expect(zh.diagnostics[0].line).toBe(2);
    expect(zh.diagnostics[0].message).not.toBe(en.diagnostics[0].message);
    expect(core.check(example('fishing'), 'en').ok).toBe(true);
  });

  it('compiles and simulates hello', () => {
    const c = core.compile(example('hello'), 'en');
    expect(c.ok).toBe(true);
    expect(c.rbf).toBeDefined();
    const sim = core.newSim(c.rbf!, { motorTypes: ['Large', 'Large', 'Large', 'Large'], programName: 'hello' });
    expect(sim.runUntil(1)).toBe('running');
    const lcd = sim.lcd();
    expect(lcd.length).toBe(178 * 128);
    expect(lcd.reduce((a, b) => a + b, 0)).toBeGreaterThan(50);
    expect(sim.soundEvents(0)[0]?.frequency).toBe(440);
    sim.free();
  });

  it('exports and imports .ev3', () => {
    const e = core.exportEv3(example('motor_touch'), 'Motor Touch', 'en');
    expect(e.ok).toBe(true);
    const i = core.importEv3(e.bytes!);
    expect(i.error).toBeUndefined();
    expect(i.text).toContain('motor.B.on(50)');
  });

  it('infers the ports of the examples from the program', () => {
    expect(core.inferPorts(example('fishing'))).toEqual({
      motors: ['none', 'large', 'large', 'none'],
      sensors: ['touch', 'touch', 'none', 'none'],
    });
    expect(core.inferPorts(example('motor_touch'))).toEqual({
      motors: ['none', 'large', 'none', 'none'],
      sensors: ['touch', 'none', 'none', 'none'],
    });
    expect(core.inferPorts('medium.A.on(5)\nwait until gyro(3).angle > 90\n')).toEqual({
      motors: ['medium', 'none', 'none', 'none'],
      sensors: ['none', 'none', 'gyro', 'none'],
    });
    expect(core.inferPorts('if :\n')).toBeNull();
  });

  it('converts text -> blocks -> text without changes', () => {
    for (const name of ['hello', 'motor_touch', 'dino', 'fishing']) {
      const src = example(name);
      const tb = core.textToBlocks(src, null, 'zh-Hant');
      expect(tb.doc).toBeDefined();
      const back = core.blocksToText(JSON.parse(JSON.stringify(tb.doc)), 'zh-Hant');
      expect(back.text).toBe(src);
    }
  });

  it('draws Chinese text (glyphs come with the compiler)', () => {
    const src = 'var n = 3\n\nscreen.text("釣魚 " + n + " 條", 10, 20)\nwait 1\n';
    expect(core.check(src, 'zh-Hant').diagnostics).toEqual([]);
    // blocks keep the text as written
    const tb = core.textToBlocks(src, null, 'zh-Hant');
    expect(core.blocksToText(JSON.parse(JSON.stringify(tb.doc)), 'zh-Hant').text).toBe(src);
    const c = core.compile(src, 'zh-Hant');
    expect(c.ok).toBe(true);
    const sim = core.newSim(c.rbf!, { motorTypes: ['Large', 'Large', 'Large', 'Large'], programName: 'zh' });
    expect(sim.runUntil(0.5)).toBe('running');
    const lcd = sim.lcd();
    const ink = (x0: number, w: number) => {
      let n = 0;
      for (let y = 20; y < 32; y++) for (let x = x0; x < x0 + w; x++) n += lcd[y * 178 + x];
      return n;
    };
    // 釣 and 魚 are dense 11x11 characters at x = 10 and 22, then a space, "3", a space, 條
    expect(ink(10, 12)).toBeGreaterThan(40);
    expect(ink(22, 12)).toBeGreaterThan(40);
    expect(ink(34, 8)).toBe(0);
    expect(ink(42, 8)).toBeGreaterThan(8);
    expect(ink(58, 12)).toBeGreaterThan(40);
    expect(lcd.reduce((a, b) => a + b, 0)).toBe(ink(10, 60));
    sim.free();
    // a character without a glyph is a warning, not an error
    const w = core.check('screen.text("\u{1F600}", 0, 0)\n', 'zh-Hant');
    expect(w.ok).toBe(true);
    expect(w.diagnostics.map((d) => d.severity)).toEqual(['warning']);
    expect(w.diagnostics[0].message).toContain('方框');
  });

  it('formats', () => {
    expect(core.format('var  a=1\n', 'en').text).toBe('var a = 1\n');
  });

  it('converts UTF-8 byte offsets', () => {
    const s = 'a「b」c';
    expect(byteToCharOffset(s, 0)).toBe(0);
    expect(byteToCharOffset(s, 1)).toBe(1);
    expect(byteToCharOffset(s, 4)).toBe(2);
    expect(byteToCharOffset(s, 5)).toBe(3);
  });
});
