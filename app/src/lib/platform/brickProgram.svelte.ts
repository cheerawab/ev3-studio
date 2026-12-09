// The program EV3 Studio put on the brick last: its variables' places in memory, so the values
// of the running program can be read back and shown by name.
import type { GlobalSymbol } from '../core';

export const brickProgram = $state({
  /** brick path of the program, '' = none downloaded in this session */
  path: '',
  name: '',
  globals: [] as GlobalSymbol[],
});

export function rememberProgram(path: string, name: string, globals: GlobalSymbol[]): void {
  brickProgram.path = path;
  brickProgram.name = name;
  brickProgram.globals = globals;
}

/** Most bytes asked for at once (text variables are 64 bytes each). */
export const MAX_RANGE = 8192;

/** The stretch of memory that holds the readable variables: [first byte, length]. */
export function variableRange(globals: GlobalSymbol[]): [number, number] {
  if (globals.length === 0) return [0, 0];
  const lo = Math.min(...globals.map((g) => g.offset));
  const hi = Math.max(...globals.map((g) => g.offset + g.size));
  return [lo, Math.min(hi - lo, MAX_RANGE)];
}

export type VarValue = number | boolean | string | null | { handle: number };

/**
 * Values of the variables from `bytes` (memory from `base` on). Numbers are 32-bit floats, a
 * truth value is one byte, text is up to 63 bytes with a zero after it. A list is a 2-byte handle
 * in this memory: its items are asked for with it (`BrickApi.lists`). Out of range = null.
 */
export function decodeVariables(globals: GlobalSymbol[], bytes: Uint8Array, base: number): { name: string; ty: GlobalSymbol['ty']; value: VarValue }[] {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return globals.map((g) => {
    const at = g.offset - base;
    let value: VarValue = null;
    if (at >= 0 && at + g.size <= bytes.length) {
      if (g.ty === 'Number') value = view.getFloat32(at, true);
      else if (g.ty === 'NumberArray') value = { handle: view.getUint16(at, true) };
      else if (g.ty === 'Bool') value = bytes[at] !== 0;
      else {
        let end = at;
        while (end < at + g.size && bytes[end] !== 0) end++;
        value = new TextDecoder().decode(bytes.subarray(at, end));
      }
    }
    return { name: g.name, ty: g.ty, value };
  });
}

/** A list as text: its first items, `…` when there are more, and the length. */
export function showList(l: { length: number; items: number[] }): string {
  const more = l.length > l.items.length ? ', …' : '';
  return `[${l.items.map(showNumber).join(', ')}${more}]`;
}

/** A number as the brick's screen would show it: whole when whole, else up to 3 decimals. */
export function showNumber(v: number): string {
  if (!Number.isFinite(v)) return String(v);
  return Number.isInteger(v) ? String(v) : String(Math.round(v * 1000) / 1000);
}

/** The modes worth choosing for each EV3 sensor type: [mode number, name key or the firmware's name]. */
export const SENSOR_MODES: Record<number, [number, string][]> = {
  16: [
    [0, 'live.m.touch'],
    [1, 'panel.m.bumps'],
  ],
  29: [
    [0, 'live.m.reflect'],
    [1, 'live.m.ambient'],
    [2, 'live.m.color'],
    [3, 'REF-RAW'],
    [4, 'RGB-RAW'],
  ],
  30: [
    [0, 'panel.m.cm'],
    [1, 'panel.m.inch'],
    [2, 'panel.m.listen'],
  ],
  32: [
    [0, 'live.m.angle'],
    [1, 'live.m.rate'],
  ],
  33: [
    [0, 'live.m.proximity'],
    [1, 'panel.m.seek'],
    [2, 'panel.m.remote'],
  ],
};
