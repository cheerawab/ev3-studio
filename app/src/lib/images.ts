// Pictures of the drawing pad. They live in the program text as one line each,
//   image logo = "30x20:5,3,2"
// (run lengths of the pixels row by row, white first; crates/ev3-ir `ImageDecl`), so they are
// saved with the program, compiled by the compiler and shown as blocks. This file reads and
// writes those lines in app.source.
import { app } from './state.svelte';
import { replaceSource, canonicalSource } from './doc.svelte';

export const MAX_W = 178;
export const MAX_H = 128;

export interface Picture {
  name: string;
  width: number;
  height: number;
  data: string;
}

const LINE = /^image[ \t]+([^\s=]+)[ \t]*=[ \t]*"(\d+)x(\d+):([\d,\s]*)"[ \t]*$/;

export function listImages(src: string = app.source): Picture[] {
  const out: Picture[] = [];
  for (const line of src.split('\n')) {
    const m = LINE.exec(line.replace(/\r$/, ''));
    if (m) out.push({ name: m[1], width: Number(m[2]), height: Number(m[3]), data: m[4].trim() });
  }
  return out;
}

/** The black pixels (1) of a picture, row by row; empty when its data does not fit. */
export function pixelsOf(p: Picture): Uint8Array {
  const total = p.width * p.height;
  const px = new Uint8Array(total);
  if (!p.data) return px;
  let at = 0;
  let black = 0;
  for (const part of p.data.split(',')) {
    const n = Number(part);
    if (!Number.isFinite(n) || at + n > total) return new Uint8Array(total);
    if (black) px.fill(1, at, at + n);
    at += n;
    black ^= 1;
  }
  return at === total ? px : new Uint8Array(total);
}

export function encodePixels(px: Uint8Array): string {
  const runs: number[] = [];
  let black = 0;
  let n = 0;
  for (const p of px) {
    if (p === black) n++;
    else {
      runs.push(n);
      black = p;
      n = 1;
    }
  }
  runs.push(n);
  return runs.join(',');
}

export function nameIsValid(name: string): boolean {
  return /^[A-Za-z_][A-Za-z0-9_]*$/.test(name) && !['var', 'def', 'image', 'thread', 'if', 'elif', 'else', 'repeat', 'forever', 'while', 'break', 'wait', 'stop', 'pass', 'True', 'False', 'and', 'or', 'not'].includes(name);
}

function lineOf(p: Picture): string {
  return `image ${p.name} = "${p.width}x${p.height}:${p.data}"`;
}

/**
 * Writes the picture into the program (a new line, or the line of the same name replaced), and
 * with `use` also a `screen.image` command at the end of the main program.
 */
export function putImage(p: Picture, use?: { x: number; y: number }): void {
  const lines = app.source.split('\n');
  const at = lines.findIndex((l) => {
    const m = LINE.exec(l.replace(/\r$/, ''));
    return m && m[1] === p.name;
  });
  if (at >= 0) lines[at] = lineOf(p);
  else {
    let last = -1;
    lines.forEach((l, i) => {
      if (LINE.test(l.replace(/\r$/, ''))) last = i;
    });
    if (last < 0) lines.forEach((l, i) => /^var[ \t]/.test(l) && (last = i));
    if (last < 0) {
      // before the first line of the program that is not a comment or empty
      const first = lines.findIndex((l) => l.trim() !== '' && !l.trim().startsWith('#'));
      last = (first < 0 ? lines.length : first) - 1;
    }
    lines.splice(last + 1, 0, lineOf(p));
  }
  let src = lines.join('\n');
  if (use) {
    if (!src.endsWith('\n')) src += '\n';
    src += `screen.image(${p.name}, ${use.x}, ${use.y})\n`;
  }
  replaceSource(src);
  canonicalSource();
}

export function removeImage(name: string): void {
  const lines = app.source.split('\n').filter((l) => {
    const m = LINE.exec(l.replace(/\r$/, ''));
    return !(m && m[1] === name);
  });
  replaceSource(lines.join('\n'));
  canonicalSource();
}
