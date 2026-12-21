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

/** Where new top-level lines go: after the last image line, else after the last var line, else before the program. */
function insertionPoint(lines: string[]): number {
  let last = -1;
  lines.forEach((l, i) => {
    if (LINE.test(l.replace(/\r$/, ''))) last = i;
  });
  if (last < 0) lines.forEach((l, i) => /^(var|def)[ \t]/.test(l) && (last = i));
  if (last < 0) {
    // before the first line of the program that is not a comment or empty
    const first = lines.findIndex((l) => l.trim() !== '' && !l.trim().startsWith('#'));
    last = (first < 0 ? lines.length : first) - 1;
  }
  return last + 1;
}

/** Removes the `def name(...)` block (its line and the indented lines below it). */
function dropDef(lines: string[], name: string): string[] {
  const at = lines.findIndex((l) => new RegExp(`^def[ \\t]+${name}[ \\t]*\\(`).test(l));
  if (at < 0) return lines;
  let end = at + 1;
  while (end < lines.length && (lines[end].trim() === '' || /^[ \t]/.test(lines[end]))) end++;
  return [...lines.slice(0, at), ...lines.slice(end)];
}

/** Puts a block of text lines (a `def`) into the program; a block of the same name is replaced. */
export function withDef(lines: string[], name: string, text: string[]): string[] {
  const rest = dropDef(lines, name);
  const at = insertionPoint(rest);
  // keep a def after the pictures it uses
  return [...rest.slice(0, at), '', ...text, '', ...rest.slice(at)];
}

export interface PutOptions {
  /** a `def` to write (replacing one of the same name) */
  def?: { name: string; lines: string[] };
  /** pictures to delete (old frames of an animation) */
  remove?: string[];
  /** a `def` to delete */
  removeDef?: string;
  /** a call to add at the end of the main program */
  use?: string;
}

/** Writes pictures (and a def) into the program in one edit, so one Undo takes it all back. */
export function putPictures(pics: Picture[], o: PutOptions = {}): void {
  let lines = app.source.split('\n').filter((l) => {
    const m = LINE.exec(l.replace(/\r$/, ''));
    return !(m && (o.remove ?? []).includes(m[1]));
  });
  for (const p of pics) {
    const at = lines.findIndex((l) => {
      const m = LINE.exec(l.replace(/\r$/, ''));
      return m && m[1] === p.name;
    });
    if (at >= 0) lines[at] = lineOf(p);
    else lines.splice(insertionPoint(lines), 0, lineOf(p));
  }
  if (o.removeDef) lines = dropDef(lines, o.removeDef);
  if (o.def) lines = withDef(lines, o.def.name, o.def.lines);
  let src = lines.join('\n');
  if (o.use) {
    if (!src.endsWith('\n')) src += '\n';
    src += `${o.use}\n`;
  }
  replaceSource(src);
  canonicalSource();
}

/** Writes one picture; with `use` also a `screen.image` command at the end of the main program. */
export function putImage(p: Picture, use?: { x: number; y: number }): void {
  putPictures([p], use ? { use: `screen.image(${p.name}, ${use.x}, ${use.y})` } : {});
}

/** Pictures `base_1`, `base_2`, … in a row: the frames of an animation. */
export function framesOf(base: string, src: string = app.source): Picture[] {
  const all = listImages(src);
  const out: Picture[] = [];
  for (let k = 1; ; k++) {
    const p = all.find((x) => x.name === `${base}_${k}`);
    if (!p) return out;
    out.push(p);
  }
}

/** The animation a picture name belongs to (`fish_2` -> `fish`), or '' when it is a plain picture. */
export function animationOf(name: string, src: string = app.source): string {
  const m = /^(.*)_(\d+)$/.exec(name);
  return m && framesOf(m[1], src).length > 1 ? m[1] : '';
}

/** The text of the user block that draws frame `f` (0, 1, 2 … then around; fractions count down) of an animation. */
export function frameDef(base: string, n: number): string[] {
  const out = [`def ${base}_frame(x, y, f):`];
  for (let k = 0; k < n; k++) {
    out.push(`    ${k === 0 ? 'if' : k === n - 1 ? 'else' : 'elif'}${k === n - 1 ? '' : ` f % ${n} < ${k + 1}`}:`);
    out.push(`        screen.image(${base}_${k + 1}, x, y)`);
  }
  return out;
}

export function removeImage(name: string): void {
  const lines = app.source.split('\n').filter((l) => {
    const m = LINE.exec(l.replace(/\r$/, ''));
    return !(m && m[1] === name);
  });
  replaceSource(lines.join('\n'));
  canonicalSource();
}
