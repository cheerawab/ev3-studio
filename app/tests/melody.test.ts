import { describe, it, expect } from 'vitest';
import { noteFreq, parseMelody, melodyLines } from '../src/lib/melody';
import { frameDef, withDef } from '../src/lib/images';

describe('melody editor', () => {
  it('knows note frequencies', () => {
    expect(noteFreq('A4')).toBe(440);
    expect(noteFreq('C4')).toBe(262);
    expect(noteFreq('C')).toBe(262);
    expect(noteFreq('F#4')).toBe(370);
    expect(noteFreq('Bb3')).toBe(233);
    expect(noteFreq('H4')).toBeNull();
  });

  it('parses beats, rests and mistakes', () => {
    const p = parseMelody('C4 R:2 E4:1/2 x9 G4:0');
    expect(p.notes).toEqual([
      { freq: 262, beats: 1 },
      { freq: 0, beats: 2 },
      { freq: 330, beats: 0.5 },
    ]);
    expect(p.bad).toEqual(['x9', 'G4:0']);
  });

  it('writes a user block', () => {
    const lines = melodyLines('tune', parseMelody('A4 R:2 A5:0.5').notes, 120, 80);
    expect(lines).toEqual(['def tune():', '    sound.tone(440, 0.5, volume=80)', '    wait 1', '    sound.tone(880, 0.25, volume=80)']);
  });
});

describe('animation block', () => {
  it('picks the frame by f, around', () => {
    expect(frameDef('fish', 3)).toEqual([
      'def fish_frame(x, y, f):',
      '    if f % 3 < 1:',
      '        screen.image(fish_1, x, y)',
      '    elif f % 3 < 2:',
      '        screen.image(fish_2, x, y)',
      '    else:',
      '        screen.image(fish_3, x, y)',
    ]);
  });

  it('replaces a block of the same name', () => {
    const a = withDef(['var a = 1', 'image p = "1x1:1"', 'screen.clear()'], 'm', ['def m():', '    pass']);
    const b = withDef(a, 'm', ['def m():', '    wait 1']);
    expect(b.join('\n')).toContain('    wait 1');
    expect(b.join('\n')).not.toContain('    pass');
    expect(b.filter((l) => l.startsWith('def m')).length).toBe(1);
    expect(b.indexOf('screen.clear()')).toBeGreaterThan(b.indexOf('def m():'));
  });
});
