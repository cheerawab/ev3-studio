// LCD drawing helpers: VM framebuffer bytes -> RGBA with crisp integer (nearest-neighbour) scaling.
// Pure functions (no DOM) so they can be unit-tested in Node.

export const LCD_W = 178;
export const LCD_H = 128;

/** Original LCD-like colours: pale grey-green background, dark grey-green pixels. */
export const LCD_BG: readonly [number, number, number] = [0xb4, 0xc0, 0xab];
export const LCD_FG: readonly [number, number, number] = [0x1c, 0x25, 0x21];

const LITTLE_ENDIAN = new Uint8Array(new Uint32Array([0x01020304]).buffer)[0] === 0x04;

/** RGBA colour packed for a Uint32Array view on canvas pixel data. */
export function packRgba(c: readonly [number, number, number], a = 255): number {
  return LITTLE_ENDIAN
    ? ((a << 24) | (c[2] << 16) | (c[1] << 8) | c[0]) >>> 0
    : ((c[0] << 24) | (c[1] << 16) | (c[2] << 8) | a) >>> 0;
}

const BG = packRgba(LCD_BG);
const FG = packRgba(LCD_FG);

/**
 * Converts the displayed LCD (178*128 bytes, row-major, 1 = dark; `null` = blank screen) into RGBA
 * pixels scaled by the integer factor `k` (each LCD pixel becomes a k x k block). Reuses `out` when
 * it has the right size (e.g. `ImageData.data`).
 */
export function lcdToRgba(lcd: Uint8Array | null, k: number, out?: Uint8ClampedArray): Uint8ClampedArray {
  k = Math.max(1, Math.floor(k));
  const w = LCD_W * k;
  const n = w * LCD_H * k;
  const buf = out && out.length === n * 4 && out.byteOffset % 4 === 0 ? out : new Uint8ClampedArray(n * 4);
  const px = new Uint32Array(buf.buffer, buf.byteOffset, n);
  const src = lcd && lcd.length >= LCD_W * LCD_H ? lcd : null;
  for (let y = 0; y < LCD_H; y++) {
    const row = y * k * w;
    const s = y * LCD_W;
    if (k === 1) {
      for (let x = 0; x < LCD_W; x++) px[row + x] = src && src[s + x] ? FG : BG;
      continue;
    }
    for (let x = 0; x < LCD_W; x++) {
      const v = src && src[s + x] ? FG : BG;
      const o = row + x * k;
      for (let i = 0; i < k; i++) px[o + i] = v;
    }
    for (let r = 1; r < k; r++) px.copyWithin(row + r * w, row, row + w);
  }
  return buf;
}

export interface LcdScale {
  /** Device pixels per LCD pixel (integer >= 1). The canvas has 178k x 128k pixels. */
  k: number;
  /** CSS size of the canvas (k / devicePixelRatio per LCD pixel). */
  cssW: number;
  cssH: number;
}

/**
 * Picks the integer device-pixel scale. `userScale` > 0: that many CSS pixels per LCD pixel
 * (rounded to whole device pixels); 0 = the largest scale that fits `availCss` CSS pixels.
 */
export function lcdScale(availCss: number, dpr: number, userScale: number): LcdScale {
  const d = Number.isFinite(dpr) && dpr > 0 ? dpr : 1;
  let k: number;
  if (userScale > 0) k = Math.max(1, Math.round(userScale * d));
  else k = Math.max(1, Math.floor((Math.max(0, availCss) * d + 1e-6) / LCD_W));
  return { k, cssW: (LCD_W * k) / d, cssH: (LCD_H * k) / d };
}

/** Number of dark pixels (used by tests and the Playwright check). */
export function darkPixels(lcd: Uint8Array): number {
  let n = 0;
  for (let i = 0; i < lcd.length; i++) if (lcd[i]) n++;
  return n;
}
