import { describe, it, expect } from 'vitest';
import { listImages, pixelsOf, encodePixels, nameIsValid } from '../src/lib/images';

describe('drawing pad pictures', () => {
  it('reads the image lines of a program', () => {
    const src = 'var a = 1\n\nimage logo = "4x3:1,2,2,2,1,1,2,1"\nimage b = "2x1:2"\n\nscreen.image(logo, 0, 0)\n';
    expect(listImages(src)).toEqual([
      { name: 'logo', width: 4, height: 3, data: '1,2,2,2,1,1,2,1' },
      { name: 'b', width: 2, height: 1, data: '2' },
    ]);
  });

  it('turns run lengths into pixels and back (the same runs as the Rust side)', () => {
    const [logo] = listImages('image logo = "4x3:1,2,2,2,1,1,2,1"');
    const px = pixelsOf(logo);
    expect([...px].join('')).toBe('011001101001');
    expect(encodePixels(px)).toBe('1,2,2,2,1,1,2,1');
    // starts black: a run of 0 white first; all white: one run
    expect(encodePixels(new Uint8Array([1, 0]))).toBe('0,1,1');
    expect(encodePixels(new Uint8Array(6))).toBe('6');
    // data that does not fit gives an empty picture
    expect([...pixelsOf({ name: 'x', width: 2, height: 2, data: '9' })]).toEqual([0, 0, 0, 0]);
  });

  it('accepts only names the language takes', () => {
    for (const ok of ['pic1', 'fish_2', '_x']) expect(nameIsValid(ok)).toBe(true);
    for (const bad of ['1pic', 'a b', 'image', 'var', '', '魚']) expect(nameIsValid(bad)).toBe(false);
  });
});
