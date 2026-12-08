// The EV3 screen (178 x 128, 1 bit) with the firmware's drawing routines, ported from the
// simulator (crates/ev3-vm/src/lcd.rs, which follows d_lcd.c), and the `screen.*` commands as
// the EV3 Studio compiler lays them out (text with Chinese glyphs: crates/ev3-compiler).

import { FONTS, GLYPHS } from './data.gen.js';

export const W = 178;
export const H = 128;
const STRIDE = 23;
const SIZE = STRIDE * H;
const FONT_FIRST = 0x20;
const FONT_LAST = 0x7f;
const FONT_HORZ = 16;
// brick-font text next to glyphs is moved down by this (font 0, 1, 2)
const ASCII_DY = [1, 1, 3];
const LINE_HEIGHT = 12;

const fonts = FONTS.map((f) => {
  const bits = new Uint8Array(f.bits.length / 2);
  for (let i = 0; i < bits.length; i++) bits[i] = parseInt(f.bits.substr(2 * i, 2), 16);
  return { w: f.w, h: f.h, bits };
});

/** Number -> DATA16 like the brick (cut off the decimals, 16-bit wrap). */
const i16 = (v) => {
  const t = Math.trunc(Math.max(-32767, Math.min(32767, Number.isFinite(v) ? v : 0)));
  return (t << 16) >> 16;
};

export class Lcd {
  constructor() {
    this.bytes = new Uint8Array(SIZE);
  }

  clear() {
    this.bytes.fill(0);
  }

  get(x, y) {
    return x >= 0 && x < W && y >= 0 && y < H && (this.bytes[(x >> 3) + y * STRIDE] >> (x & 7)) & 1;
  }

  pixel(color, x, y) {
    if (x >= 0 && x < W && y >= 0 && y < H) {
      const i = (x >> 3) + y * STRIDE;
      if (color) this.bytes[i] |= 1 << (x & 7);
      else this.bytes[i] &= ~(1 << (x & 7));
    }
  }

  line(color, x0, y0, x1, y1) {
    const xlen = Math.abs(x1 - x0);
    const xinc = x0 < x1 ? 1 : -1;
    const ylen = Math.abs(y1 - y0);
    const yinc = y0 < y1 ? 1 : -1;
    let diff = xlen - ylen;
    this.pixel(color, x0, y0);
    let steps = 0;
    while ((x0 !== x1 || y0 !== y1) && steps++ < 100000) {
      const tmp = diff << 1;
      if (tmp > -ylen) {
        diff -= ylen;
        x0 += xinc;
      }
      if (tmp < xlen) {
        diff += xlen;
        y0 += yinc;
      }
      this.pixel(color, x0, y0);
    }
  }

  circle(color, x0, y0, r, filled) {
    const plot = (x, y) => {
      if (filled) {
        this.line(color, x0 - x, y0 + y, x0 + x, y0 + y);
        this.line(color, x0 - x, y0 - y, x0 + x, y0 - y);
        this.line(color, x0 - y, y0 + x, x0 + y, y0 + x);
        this.line(color, x0 - y, y0 - x, x0 + y, y0 - x);
      } else {
        for (const [dx, dy] of [[x, y], [-x, y], [x, -y], [-x, -y], [y, x], [-y, x], [y, -x], [-y, -x]]) this.pixel(color, x0 + dx, y0 + dy);
      }
    };
    let x = 0;
    let y = r;
    let p = 3 - 2 * r;
    while (x < y) {
      plot(x, y);
      if (p < 0) p += 4 * x + 6;
      else {
        p += 4 * (x - y) + 10;
        y -= 1;
      }
      x += 1;
    }
    plot(x, y);
  }

  rect(color, x0, y0, w, h) {
    const x1 = x0 + w - 1;
    const y1 = y0 + h - 1;
    this.line(color, x0, y0, x1, y0);
    this.line(color, x1, y0, x1, y1);
    this.line(color, x1, y1, x0, y1);
    this.line(color, x0, y1, x0, y0);
  }

  fillRect(color, x0, y0, w, h) {
    for (let y = y0; y < y0 + h; y++) for (let x = x0; x < x0 + w; x++) this.pixel(color, x, y);
  }

  char(color, x0, y0, font, ch) {
    const f = fonts[font];
    if (ch < FONT_FIRST || ch > FONT_LAST) return;
    const c = ch - FONT_FIRST;
    const bpc = (f.w + 7) >> 3;
    let idx = (c % FONT_HORZ) * bpc + Math.trunc(c / FONT_HORZ) * bpc * f.h * FONT_HORZ;
    if (f.w % 8 === 0 && x0 % 8 === 0) {
      // font aligned: whole bytes are copied
      let lcd = ((x0 >> 3) + y0 * STRIDE) << 16 >> 16;
      for (let h = f.h; h > 0; h--) {
        for (let t = 0; t < f.w / 8; t++) {
          if (lcd >= 0 && lcd < SIZE && lcd + t < SIZE) {
            const src = f.bits[idx + t] ?? 0;
            this.bytes[lcd + t] = color ? src : ~src & 0xff;
          }
        }
        idx += (f.w * FONT_HORZ) / 8;
        lcd = (lcd + STRIDE) << 16 >> 16;
      }
    } else {
      for (let row = 0; row < f.h; row++) {
        let tx = x0;
        for (let x = 0; x < bpc; x++) {
          let byte = f.bits[idx + x] ?? 0;
          for (let t = 0; t < 8 && tx < x0 + f.w; t++) {
            const on = byte & 1;
            this.pixel(color ? on : 1 - on, tx, y0 + row);
            byte >>= 1;
            tx += 1;
          }
        }
        idx += bpc * FONT_HORZ;
      }
    }
  }

  text(color, x0, y0, font, s) {
    const f = fonts[font];
    for (let i = 0; i < s.length; i++) {
      if (x0 < W - f.w) {
        this.char(color, x0, y0, font, s.charCodeAt(i));
        x0 += f.w;
      }
    }
  }

  /** One glyph cell: background, then the character (scale 1 or 2). */
  glyph(fg, bg, x, y, ch, scale) {
    const g = GLYPHS[ch] ?? [12, 1, [0, 4094, 2050, 2050, 2050, 2050, 2050, 2050, 2050, 2050, 2050, 4094, 0, 0]];
    const [adv, full, rows] = g;
    if (adv > 0) this.fillRect(bg, x, y, adv * scale, LINE_HEIGHT * scale);
    for (let r = 0; r < 14; r++) {
      for (let c = 0; c < 13; c++) {
        if ((rows[r] >> c) & 1) this.fillRect(fg, x + (c - full) * scale, y + (r - 1) * scale, scale, scale);
      }
    }
    return adv * scale;
  }
}

/** Numbers as the brick writes them: up to 4 decimals, zeros at the end cut off. */
function str(v) {
  if (typeof v === 'string') return v;
  if (typeof v === 'boolean') return v ? 'True' : 'False';
  let s = v.toFixed(4);
  if (s.includes('.')) s = s.replace(/0+$/, '').replace(/\.$/, '');
  return s === '-0' ? '0' : s;
}

/** The `screen.*` commands of the EV3 Studio language on an Lcd. */
export function makeScreen(lcd) {
  const col = (o) => (o && o.invert ? 0 : 1);
  return {
    clear() {
      lcd.clear();
    },
    line(x1, y1, x2, y2, o) {
      lcd.line(col(o), i16(x1), i16(y1), i16(x2), i16(y2));
    },
    rect(x, y, w, h, o) {
      if (o && o.fill) lcd.fillRect(col(o), i16(x), i16(y), i16(w), i16(h));
      else lcd.rect(col(o), i16(x), i16(y), i16(w), i16(h));
    },
    circle(x, y, r, o) {
      lcd.circle(col(o), i16(x), i16(y), i16(r), !!(o && o.fill));
    },
    pixel(x, y, o) {
      lcd.pixel(col(o), i16(x), i16(y));
    },
    text(value, x, y, o) {
      const s = str(value);
      const font = (o && o.font) || 0;
      const fg = col(o);
      let px = i16(x);
      const py = i16(y);
      if (!/[^\x00-\x7f]/.test(s)) {
        lcd.text(fg, px, py, font, s);
        return;
      }
      // text with glyphs: runs of brick-font characters get the line's background and sit
      // a little lower, every other character is a glyph cell
      const scale = font === 2 ? 2 : 1;
      const cw = 8 * scale;
      for (const run of s.match(/[\x00-\x7f]+|[^\x00-\x7f]/g)) {
        if (run.charCodeAt(0) < 0x80) {
          lcd.fillRect(1 - fg, px, py, run.length * cw, LINE_HEIGHT * scale);
          lcd.text(fg, px, py + ASCII_DY[font], font, run);
          px += run.length * cw;
        } else {
          px += lcd.glyph(fg, 1 - fg, px, py, run, scale);
        }
      }
    },
  };
}
