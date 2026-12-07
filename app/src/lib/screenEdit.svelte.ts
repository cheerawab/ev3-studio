// Shared state for editing a selected Display block directly on the simulated LCD
// (ScreenOverlay.svelte). The block editor publishes the selected screen block here and
// registers a setter that writes dragged coordinates back into the block's number inputs.

export type ScreenShapeKind = 'text' | 'line' | 'rect' | 'circle' | 'pixel';

export interface ScreenShape {
  blockId: string;
  kind: ScreenShapeKind;
  /** Coordinates by input name (X, Y, X1, Y1, X2, Y2, W, H, R). null = not a plain number (an expression): not draggable. */
  v: Record<string, number | null>;
  /** Text shown by a text block ('' when the value is not a plain text/number). */
  text: string;
  /** 0 normal 8x9, 1 bold 8x8, 2 large 16x16. */
  font: number;
  fill: boolean;
  white: boolean;
}

/** Block type -> shape kind (only blocks with coordinates). */
export const SCREEN_KINDS: Record<string, ScreenShapeKind> = {
  ev3_screen_text: 'text',
  ev3_screen_line: 'line',
  ev3_screen_rect: 'rect',
  ev3_screen_circle: 'circle',
  ev3_screen_pixel: 'pixel',
};

/** Coordinate inputs per kind. */
export const SCREEN_INPUTS: Record<ScreenShapeKind, string[]> = {
  text: ['X', 'Y'],
  line: ['X1', 'Y1', 'X2', 'Y2'],
  rect: ['X', 'Y', 'W', 'H'],
  circle: ['X', 'Y', 'R'],
  pixel: ['X', 'Y'],
};

/** Character cell of the brick fonts (width, height) by font number. */
export const FONT_CELL: Record<number, [number, number]> = { 0: [8, 9], 1: [8, 8], 2: [16, 16] };

/**
 * Size of a text on the LCD (width, height). Characters outside ASCII (Chinese ...) are drawn
 * as 12 px glyphs (24 px with the large font), and a line with such characters is 12 (24) px high.
 * (Mirrors the compiler: crates/ev3-compiler text_pieces; narrow accented letters are a bit
 * narrower than assumed here.)
 */
export function textBox(text: string, font: number): [number, number] {
  const cell = FONT_CELL[font] ?? FONT_CELL[0];
  const scale = font === 2 ? 2 : 1;
  let w = 0;
  let glyphs = false;
  for (const ch of text) {
    if (ch.charCodeAt(0) < 0x80) w += cell[0];
    else {
      w += 12 * scale;
      glyphs = true;
    }
  }
  return [Math.max(cell[0], w), glyphs ? 12 * scale : cell[1]];
}

export const screenEdit = $state({ shape: null as ScreenShape | null });

type Setter = (blockId: string, values: Record<string, number>, phase: 'start' | 'move' | 'end') => void;
let setter: Setter | null = null;

export function registerScreenSetter(fn: Setter | null): void {
  setter = fn;
}

/** Writes coordinates into the selected block. `phase` groups one drag into one undo step. */
export function setScreenValues(values: Record<string, number>, phase: 'start' | 'move' | 'end'): void {
  const s = screenEdit.shape;
  if (!s || !setter) return;
  for (const k of Object.keys(values)) {
    if (s.v[k] === null || s.v[k] === undefined) delete values[k];
  }
  for (const [k, val] of Object.entries(values)) s.v[k] = val;
  setter(s.blockId, values, phase);
}

/** Clamp to the LCD and round to whole pixels. */
export function lcdClamp(v: number, max: number): number {
  return Math.max(0, Math.min(max, Math.round(v)));
}
