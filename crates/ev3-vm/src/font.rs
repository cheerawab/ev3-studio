//! Brick fonts in the firmware's in-memory layout (d_lcd.c `FONTINFO`): 16 glyphs per bitmap
//! row starting at 0x20, `(width + 7) / 8` bytes per glyph row, LSB = leftmost pixel, 1 = on.
//!
//! The real fonts are loaded at run time from BMP files (never committed). Without them the
//! ORIGINAL fallback fonts below are used (drawn for EV3 Studio, MIT, not derived from LEGO's
//! bitmaps), one design per cell size:
//! - NORMAL 8x9: hand-drawn `NORMAL_SHEET`, glyphs 5-7 px wide in cell columns 1..7 (column 0
//!   is the gap), caps rows 0..6, x-height rows 2..6, descenders rows 7..8;
//! - SMALL (bold) 8x8: the NORMAL design with 2-px vertical strokes (`embolden`, which never
//!   closes a 1-px gap), descender rows merged into row 7, plus hand-drawn `BOLD_OVERRIDES`;
//! - LARGE 16x16: the NORMAL design scaled with Scale2x/EPX (smooth diagonals), descenders
//!   compressed from 4 to 2 rows;
//! - TINY 5x7: `GLYPHS_5X7`.

use std::path::Path;

pub const NORMAL_FONT: usize = 0;
pub const SMALL_FONT: usize = 1;

/// File names of the brick font bitmaps, indexed by font number.
pub const FONT_FILES: [&str; 4] =
    ["brick_font_2011_v1.3-regular.bmp", "brick_font_2011_v1.3-bold.bmp", "brick_font_LARGE.bmp", "small_font.bmp"];

/// (width, height) of each font (d_lcd.c FontInfo).
pub const FONT_SIZES: [(i16, i16); 4] = [(8, 9), (8, 8), (16, 16), (5, 7)];

pub const FONT_HORZ: i16 = 16;
pub const FONT_FIRST: i16 = 0x20;
pub const FONT_LAST: i16 = 0x7F;
const GLYPHS: usize = 96;
const GLYPH_ROWS: usize = 6;

#[derive(Clone, Debug)]
pub struct Font {
    pub width: i16,
    pub height: i16,
    bits: Vec<u8>,
}

impl Font {
    fn empty(width: i16, height: i16) -> Font {
        let bpc = ((width + 7) / 8) as usize;
        Font { width, height, bits: vec![0; bpc * FONT_HORZ as usize * height as usize * GLYPH_ROWS] }
    }

    fn bytes_per_char(&self) -> usize {
        ((self.width + 7) / 8) as usize
    }

    fn stride(&self) -> usize {
        self.bytes_per_char() * FONT_HORZ as usize
    }

    /// Byte of the font bitmap (`pFontBits[i]`); outside the table = 0.
    pub fn byte(&self, i: i32) -> u8 {
        if i < 0 {
            return 0;
        }
        self.bits.get(i as usize).copied().unwrap_or(0)
    }

    fn set(&mut self, glyph: usize, gx: usize, gy: usize) {
        let idx = (glyph / 16) * self.height as usize * self.stride() + gy * self.stride() + (glyph % 16) * self.bytes_per_char() + gx / 8;
        if let Some(b) = self.bits.get_mut(idx) {
            *b |= 1 << (gx % 8);
        }
    }
}

#[derive(Clone, Debug)]
pub struct Fonts {
    pub f: [Font; 4],
}

impl Fonts {
    pub fn get(&self, font: i8) -> &Font {
        &self.f[(font.clamp(0, 3)) as usize]
    }
}

/// Loads the four brick fonts from `dir`.
pub fn load_dir(dir: &Path) -> Result<Fonts, String> {
    let mut fonts = Vec::new();
    for (i, name) in FONT_FILES.iter().enumerate() {
        let path = dir.join(name);
        let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (w, h) = FONT_SIZES[i];
        fonts.push(from_bmp(&data, w, h).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    let f: [Font; 4] = fonts.try_into().map_err(|_| "font count".to_string())?;
    Ok(Fonts { f })
}

/// Loads fonts from BMP bytes (normal, bold, large, tiny). Missing or empty entries keep the
/// fallback font of that size.
pub fn load_bytes(files: &[Vec<u8>]) -> Result<Fonts, String> {
    let mut fonts = fallback();
    for (i, data) in files.iter().enumerate().take(4) {
        if !data.is_empty() {
            let (w, h) = FONT_SIZES[i];
            fonts.f[i] = from_bmp(data, w, h).map_err(|e| format!("{}: {e}", FONT_FILES[i]))?;
        }
    }
    Ok(fonts)
}

/// 24/32-bit uncompressed BMP, dark pixel = on. Glyph cells are `(w+7)/8*8` pixels wide in the
/// bitmap (the layout of the firmware's xbm files), `h` pixels high, 16 per row.
pub fn from_bmp(data: &[u8], w: i16, h: i16) -> Result<Font, String> {
    let u16_at = |i: usize| -> Result<u16, String> {
        data.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or_else(|| "truncated BMP".to_string())
    };
    let u32_at = |i: usize| -> Result<u32, String> {
        data.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or_else(|| "truncated BMP".to_string())
    };
    if data.len() < 54 || &data[0..2] != b"BM" {
        return Err("not a BMP file".into());
    }
    let off = u32_at(10)? as usize;
    let bw = u32_at(18)? as i32;
    let bh = u32_at(22)? as i32;
    let bpp = u16_at(28)?;
    let comp = u32_at(30)?;
    if bpp != 24 && bpp != 32 {
        return Err(format!("unsupported BMP depth {bpp} (need 24 or 32 bit)"));
    }
    if comp != 0 && !(comp == 3 && bpp == 32) {
        return Err("compressed BMP not supported".into());
    }
    let cellw = ((w + 7) / 8 * 8) as i32;
    if bw <= 0 || bh == 0 || bw < 15 * cellw + w as i32 || bh.abs() < 6 * h as i32 {
        return Err(format!("BMP is {bw}x{} but the font needs {}x{}", bh.abs(), 15 * cellw + w as i32, 6 * h as i32));
    }
    let bytespp = (bpp / 8) as usize;
    let stride = (bw as usize * bytespp).div_ceil(4) * 4;
    let rows = bh.unsigned_abs() as usize;
    if data.len() < off + stride * rows {
        return Err("truncated BMP pixel data".into());
    }
    let dark = |x: usize, y: usize| -> bool {
        let row = if bh > 0 { rows - 1 - y } else { y };
        let p = off + row * stride + x * bytespp;
        let (b, g, r) = (data[p] as u32, data[p + 1] as u32, data[p + 2] as u32);
        r + g + b < 384
    };
    let mut font = Font::empty(w, h);
    for glyph in 0..GLYPHS {
        for gy in 0..h as usize {
            for gx in 0..w as usize {
                let x = (glyph % 16) * cellw as usize + gx;
                let y = (glyph / 16) * h as usize + gy;
                if x < bw as usize && dark(x, y) {
                    font.set(glyph, gx, gy);
                }
            }
        }
    }
    Ok(font)
}

/// Original 5x7 glyphs (EV3 Studio, MIT), rows top to bottom, bit 4 = leftmost pixel.
#[rustfmt::skip]
const GLYPHS_5X7: [[u8; 7]; GLYPHS] = [
    [0x00,0x00,0x00,0x00,0x00,0x00,0x00], // ' '
    [0x04,0x04,0x04,0x04,0x04,0x00,0x04], // !
    [0x0A,0x0A,0x00,0x00,0x00,0x00,0x00], // "
    [0x0A,0x1F,0x0A,0x0A,0x1F,0x0A,0x00], // #
    [0x04,0x0F,0x14,0x0E,0x05,0x1E,0x04], // $
    [0x19,0x1A,0x02,0x04,0x08,0x0B,0x13], // %
    [0x0C,0x12,0x14,0x08,0x15,0x12,0x0D], // &
    [0x04,0x04,0x00,0x00,0x00,0x00,0x00], // '
    [0x02,0x04,0x08,0x08,0x08,0x04,0x02], // (
    [0x08,0x04,0x02,0x02,0x02,0x04,0x08], // )
    [0x00,0x04,0x15,0x0E,0x15,0x04,0x00], // *
    [0x00,0x04,0x04,0x1F,0x04,0x04,0x00], // +
    [0x00,0x00,0x00,0x00,0x06,0x04,0x08], // ,
    [0x00,0x00,0x00,0x1F,0x00,0x00,0x00], // -
    [0x00,0x00,0x00,0x00,0x00,0x0C,0x0C], // .
    [0x01,0x02,0x02,0x04,0x08,0x08,0x10], // /
    [0x0E,0x11,0x13,0x15,0x19,0x11,0x0E], // 0
    [0x04,0x0C,0x04,0x04,0x04,0x04,0x0E], // 1
    [0x0E,0x11,0x01,0x02,0x04,0x08,0x1F], // 2
    [0x1E,0x01,0x01,0x0E,0x01,0x01,0x1E], // 3
    [0x02,0x06,0x0A,0x12,0x1F,0x02,0x02], // 4
    [0x1F,0x10,0x1E,0x01,0x01,0x11,0x0E], // 5
    [0x06,0x08,0x10,0x1E,0x11,0x11,0x0E], // 6
    [0x1F,0x01,0x02,0x04,0x08,0x08,0x08], // 7
    [0x0E,0x11,0x11,0x0E,0x11,0x11,0x0E], // 8
    [0x0E,0x11,0x11,0x0F,0x01,0x02,0x0C], // 9
    [0x00,0x0C,0x0C,0x00,0x0C,0x0C,0x00], // :
    [0x00,0x0C,0x0C,0x00,0x0C,0x04,0x08], // ;
    [0x02,0x04,0x08,0x10,0x08,0x04,0x02], // <
    [0x00,0x00,0x1F,0x00,0x1F,0x00,0x00], // =
    [0x08,0x04,0x02,0x01,0x02,0x04,0x08], // >
    [0x0E,0x11,0x01,0x02,0x04,0x00,0x04], // ?
    [0x0E,0x11,0x17,0x15,0x17,0x10,0x0E], // @
    [0x0E,0x11,0x11,0x1F,0x11,0x11,0x11], // A
    [0x1E,0x11,0x11,0x1E,0x11,0x11,0x1E], // B
    [0x0E,0x11,0x10,0x10,0x10,0x11,0x0E], // C
    [0x1C,0x12,0x11,0x11,0x11,0x12,0x1C], // D
    [0x1F,0x10,0x10,0x1E,0x10,0x10,0x1F], // E
    [0x1F,0x10,0x10,0x1E,0x10,0x10,0x10], // F
    [0x0E,0x11,0x10,0x17,0x11,0x11,0x0F], // G
    [0x11,0x11,0x11,0x1F,0x11,0x11,0x11], // H
    [0x0E,0x04,0x04,0x04,0x04,0x04,0x0E], // I
    [0x07,0x02,0x02,0x02,0x02,0x12,0x0C], // J
    [0x11,0x12,0x14,0x18,0x14,0x12,0x11], // K
    [0x10,0x10,0x10,0x10,0x10,0x10,0x1F], // L
    [0x11,0x1B,0x15,0x15,0x11,0x11,0x11], // M
    [0x11,0x11,0x19,0x15,0x13,0x11,0x11], // N
    [0x0E,0x11,0x11,0x11,0x11,0x11,0x0E], // O
    [0x1E,0x11,0x11,0x1E,0x10,0x10,0x10], // P
    [0x0E,0x11,0x11,0x11,0x15,0x12,0x0D], // Q
    [0x1E,0x11,0x11,0x1E,0x14,0x12,0x11], // R
    [0x0F,0x10,0x10,0x0E,0x01,0x01,0x1E], // S
    [0x1F,0x04,0x04,0x04,0x04,0x04,0x04], // T
    [0x11,0x11,0x11,0x11,0x11,0x11,0x0E], // U
    [0x11,0x11,0x11,0x11,0x11,0x0A,0x04], // V
    [0x11,0x11,0x11,0x15,0x15,0x15,0x0A], // W
    [0x11,0x11,0x0A,0x04,0x0A,0x11,0x11], // X
    [0x11,0x11,0x11,0x0A,0x04,0x04,0x04], // Y
    [0x1F,0x01,0x02,0x04,0x08,0x10,0x1F], // Z
    [0x0E,0x08,0x08,0x08,0x08,0x08,0x0E], // [
    [0x10,0x08,0x08,0x04,0x02,0x02,0x01], // backslash
    [0x0E,0x02,0x02,0x02,0x02,0x02,0x0E], // ]
    [0x04,0x0A,0x11,0x00,0x00,0x00,0x00], // ^
    [0x00,0x00,0x00,0x00,0x00,0x00,0x1F], // _
    [0x08,0x04,0x00,0x00,0x00,0x00,0x00], // `
    [0x00,0x00,0x0E,0x01,0x0F,0x11,0x0F], // a
    [0x10,0x10,0x16,0x19,0x11,0x11,0x1E], // b
    [0x00,0x00,0x0E,0x10,0x10,0x11,0x0E], // c
    [0x01,0x01,0x0D,0x13,0x11,0x11,0x0F], // d
    [0x00,0x00,0x0E,0x11,0x1F,0x10,0x0E], // e
    [0x06,0x09,0x08,0x1C,0x08,0x08,0x08], // f
    [0x00,0x0F,0x11,0x11,0x0F,0x01,0x0E], // g
    [0x10,0x10,0x16,0x19,0x11,0x11,0x11], // h
    [0x04,0x00,0x0C,0x04,0x04,0x04,0x0E], // i
    [0x02,0x00,0x06,0x02,0x02,0x12,0x0C], // j
    [0x10,0x10,0x12,0x14,0x18,0x14,0x12], // k
    [0x0C,0x04,0x04,0x04,0x04,0x04,0x0E], // l
    [0x00,0x00,0x1A,0x15,0x15,0x11,0x11], // m
    [0x00,0x00,0x16,0x19,0x11,0x11,0x11], // n
    [0x00,0x00,0x0E,0x11,0x11,0x11,0x0E], // o
    [0x00,0x00,0x1E,0x11,0x1E,0x10,0x10], // p
    [0x00,0x00,0x0D,0x13,0x0F,0x01,0x01], // q
    [0x00,0x00,0x16,0x19,0x10,0x10,0x10], // r
    [0x00,0x00,0x0E,0x10,0x0E,0x01,0x1E], // s
    [0x08,0x08,0x1C,0x08,0x08,0x09,0x06], // t
    [0x00,0x00,0x11,0x11,0x11,0x13,0x0D], // u
    [0x00,0x00,0x11,0x11,0x11,0x0A,0x04], // v
    [0x00,0x00,0x11,0x11,0x15,0x15,0x0A], // w
    [0x00,0x00,0x11,0x0A,0x04,0x0A,0x11], // x
    [0x00,0x00,0x11,0x11,0x0F,0x01,0x0E], // y
    [0x00,0x00,0x1F,0x02,0x04,0x08,0x1F], // z
    [0x02,0x04,0x04,0x08,0x04,0x04,0x02], // {
    [0x04,0x04,0x04,0x04,0x04,0x04,0x04], // |
    [0x08,0x04,0x04,0x02,0x04,0x04,0x08], // }
    [0x00,0x00,0x08,0x15,0x02,0x00,0x00], // ~
    [0x15,0x0A,0x15,0x0A,0x15,0x0A,0x15], // DEL
];

/// NORMAL 8x9 font, drawn for EV3 Studio (MIT). 12 bands of 8 glyphs (0x20..0x7F, the last one
/// is a placeholder box for DEL); each band is a `;` label line and 9 pixel rows. A glyph is 7
/// columns wide (`#` = on) and goes into cell columns 1..7; cell column 0 stays empty so
/// neighbouring characters never touch. Rows 0..6: caps and ascenders, rows 2..6: x-height,
/// rows 7..8: descenders.
const NORMAL_SHEET: &str = r#"
; sp      !       "       #       $       %       &       '
....... ..#.... .#..#.. .#..#.. ..#.... .#....# .##.... ..#....
....... ..#.... .#..#.. .#..#.. .####.. #.#..#. #..#... ..#....
....... ..#.... .#..#.. ######. #.#.... .#..#.. #..#... ..#....
....... ..#.... ....... .#..#.. .###... ...#... .##.... .......
....... ..#.... ....... ######. ..#.#.. ..#..#. #..#.#. .......
....... ....... ....... .#..#.. ####... .#..#.# #...#.. .......
....... ..#.... ....... .#..#.. ..#.... #....#. .###.#. .......
....... ....... ....... ....... ....... ....... ....... .......
....... ....... ....... ....... ....... ....... ....... .......
; (       )       *       +       ,       -       .       /
...#... .#..... ....... ....... ....... ....... ....... .....#.
..#.... ..#.... ..#.... ..#.... ....... ....... ....... ....#..
.#..... ...#... #.#.#.. ..#.... ....... ....... ....... ...#...
.#..... ...#... .###... #####.. ....... #####.. ....... ...#...
.#..... ...#... #.#.#.. ..#.... ....... ....... ....... ..#....
.#..... ...#... ..#.... ..#.... ..##... ....... ..##... .#.....
..#.... ..#.... ....... ....... ..##... ....... ..##... #......
...#... .#..... ....... ....... ...#... ....... ....... .......
....... ....... ....... ....... ..#.... ....... ....... .......
; 0       1       2       3       4       5       6       7
.####.. ...#... .####.. .####.. ...##.. ######. ..###.. ######.
#....#. ..##... #....#. #....#. ..#.#.. #...... .#..... .....#.
#...##. .#.#... .....#. .....#. .#..#.. #####.. #...... ....#..
#..#.#. ...#... ...##.. ..###.. #...#.. .....#. #####.. ...#...
#.#..#. ...#... .##.... .....#. ######. .....#. #....#. ..#....
##...#. ...#... #...... #....#. ....#.. #....#. #....#. ..#....
.####.. .#####. ######. .####.. ....#.. .####.. .####.. ..#....
....... ....... ....... ....... ....... ....... ....... .......
....... ....... ....... ....... ....... ....... ....... .......
; 8       9       :       ;       <       =       >       ?
.####.. .####.. ....... ....... ....#.. ....... .#..... .####..
#....#. #....#. ....... ....... ...#... ....... ..#.... #....#.
#....#. #....#. ..##... ..##... ..#.... #####.. ...#... .....#.
.####.. .#####. ..##... ..##... .#..... ....... ....#.. ...##..
#....#. .....#. ....... ....... ..#.... #####.. ...#... ..#....
#....#. ....#.. ..##... ..##... ...#... ....... ..#.... .......
.####.. .###... ..##... ..##... ....#.. ....... .#..... ..#....
....... ....... ....... ...#... ....... ....... ....... .......
....... ....... ....... ..#.... ....... ....... ....... .......
; @       A       B       C       D       E       F       G
.####.. ..##... #####.. .####.. ####... ######. ######. .####..
#....#. .#..#.. #....#. #....#. #...#.. #...... #...... #....#.
#..###. #....#. #....#. #...... #....#. #...... #...... #......
#.#..#. #....#. #####.. #...... #....#. #####.. #####.. #..###.
#..###. ######. #....#. #...... #....#. #...... #...... #....#.
#...... #....#. #....#. #....#. #...#.. #...... #...... #....#.
.####.. #....#. #####.. .####.. ####... ######. #...... .####..
....... ....... ....... ....... ....... ....... ....... .......
....... ....... ....... ....... ....... ....... ....... .......
; H       I       J       K       L       M       N       O
#....#. #####.. ..####. #....#. #...... #.....# #....#. .####..
#....#. ..#.... ....#.. #...#.. #...... ##...## ##...#. #....#.
#....#. ..#.... ....#.. #..#... #...... #.#.#.# #.#..#. #....#.
######. ..#.... ....#.. ###.... #...... #..#..# #..#.#. #....#.
#....#. ..#.... ....#.. #..#... #...... #.....# #...##. #....#.
#....#. ..#.... #...#.. #...#.. #...... #.....# #....#. #....#.
#....#. #####.. .###... #....#. ######. #.....# #....#. .####..
....... ....... ....... ....... ....... ....... ....... .......
....... ....... ....... ....... ....... ....... ....... .......
; P       Q       R       S       T       U       V       W
#####.. .####.. #####.. .####.. #####.. #....#. #....#. #.....#
#....#. #....#. #....#. #....#. ..#.... #....#. #....#. #.....#
#....#. #....#. #....#. #...... ..#.... #....#. #....#. #.....#
#####.. #....#. #####.. .####.. ..#.... #....#. .#..#.. #..#..#
#...... #..#.#. #..#... .....#. ..#.... #....#. .#..#.. #..#..#
#...... #...#.. #...#.. #....#. ..#.... #....#. ..##... #.#.#.#
#...... .###.#. #....#. .####.. ..#.... .####.. ..##... .#...#.
....... ....... ....... ....... ....... ....... ....... .......
....... ....... ....... ....... ....... ....... ....... .......
; X       Y       Z       [       \       ]       ^       _
#....#. #...#.. ######. .###... #...... .###... ..#.... .......
#....#. #...#.. .....#. .#..... .#..... ...#... .#.#... .......
.#..#.. .#.#... ....#.. .#..... ..#.... ...#... #...#.. .......
..##... ..#.... ...#... .#..... ..#.... ...#... ....... .......
.#..#.. ..#.... ..#.... .#..... ...#... ...#... ....... .......
#....#. ..#.... .#..... .#..... ....#.. ...#... ....... .......
#....#. ..#.... ######. .#..... .....#. ...#... ....... .......
....... ....... ....... .###... ....... .###... ....... ######.
....... ....... ....... ....... ....... ....... ....... .......
; `       a       b       c       d       e       f       g
.#..... ....... #...... ....... .....#. ....... ...##.. .......
..#.... ....... #...... ....... .....#. ....... ..#.... .......
....... .####.. #####.. .####.. .#####. .####.. #####.. .#####.
....... .....#. #....#. #....#. #....#. #....#. ..#.... #....#.
....... .#####. #....#. #...... #....#. ######. ..#.... #....#.
....... #....#. #....#. #....#. #....#. #...... ..#.... #....#.
....... .#####. #####.. .####.. .#####. .####.. ..#.... .#####.
....... ....... ....... ....... ....... ....... ....... .....#.
....... ....... ....... ....... ....... ....... ....... .####..
; h       i       j       k       l       m       n       o
#...... ..#.... ....#.. #...... .##.... ....... ....... .......
#...... ....... ....... #...... ..#.... ....... ....... .......
#.###.. .##.... ...##.. #...#.. ..#.... ###.##. #.###.. .####..
##...#. ..#.... ....#.. #..#... ..#.... #..#..# ##...#. #....#.
#....#. ..#.... ....#.. ###.... ..#.... #..#..# #....#. #....#.
#....#. ..#.... ....#.. #..#... ..#.... #..#..# #....#. #....#.
#....#. .###... ....#.. #...#.. .###... #..#..# #....#. .####..
....... ....... #...#.. ....... ....... ....... ....... .......
....... ....... .###... ....... ....... ....... ....... .......
; p       q       r       s       t       u       v       w
....... ....... ....... ....... ..#.... ....... ....... .......
....... ....... ....... ....... ..#.... ....... ....... .......
#####.. .#####. #.###.. .#####. #####.. #....#. #....#. #.....#
#....#. #....#. ##...#. #...... ..#.... #....#. #....#. #.....#
#....#. #....#. #...... .####.. ..#.... #....#. .#..#.. #..#..#
#....#. #....#. #...... .....#. ..#.... #...##. .#..#.. #.#.#.#
#####.. .#####. #...... #####.. ...##.. .###.#. ..##... .#...#.
#...... .....#. ....... ....... ....... ....... ....... .......
#...... .....#. ....... ....... ....... ....... ....... .......
; x       y       z       {       |       }       ~       DEL
....... ....... ....... ...##.. ..#.... .##.... ....... ######.
....... ....... ....... ...#... ..#.... ..#.... ....... #....#.
#....#. #....#. ######. ...#... ..#.... ..#.... ....... #....#.
.#..#.. #....#. ....#.. .##.... ..#.... ...##.. .##..#. #....#.
..##... #....#. ..##... ...#... ..#.... ..#.... #..##.. #....#.
.#..#.. #....#. .#..... ...#... ..#.... ..#.... ....... #....#.
#....#. .#####. ######. ...#... ..#.... ..#.... ....... ######.
....... .....#. ....... ...##.. ..#.... .##.... ....... .......
....... .####.. ....... ....... ....... ....... ....... .......
"#;

/// Bold (SMALL 8x8) glyphs drawn by hand where the automatic result does not work: letters with
/// descenders (raised 4-row body, 1-row descender instead of the merged rows 7|8), 2x2 dots like
/// `!` and `i`, and the dense 7-column letters. 8 rows, same columns as [`NORMAL_SHEET`].
#[rustfmt::skip]
const BOLD_OVERRIDES: &[(char, [&str; 8])] = &[
    ('%', ["##....#", "##...##", "....##.", "...##..", "..##...", ".##..##", "##...##", "......."]),
    (',', [".......", ".......", ".......", ".......", ".......", "..##...", "..##...", ".##...."]),
    ('.', [".......", ".......", ".......", ".......", ".......", "..##...", "..##...", "......."]),
    (':', [".......", ".......", "..##...", "..##...", ".......", "..##...", "..##...", "......."]),
    (';', [".......", ".......", "..##...", "..##...", ".......", "..##...", "..##...", ".##...."]),
    ('M', ["##...##", "###.###", "##.#.##", "##.#.##", "##...##", "##...##", "##...##", "......."]),
    ('W', ["##...##", "##...##", "##...##", "##.#.##", "##.#.##", "##.#.##", ".##.##.", "......."]),
    ('g', [".......", ".......", ".######", "##...##", "##...##", ".######", ".....##", ".#####."]),
    ('j', ["....##.", ".......", "...###.", "....##.", "....##.", "....##.", "##..##.", ".####.."]),
    ('m', [".......", ".......", "###.###", "##.#.##", "##.#.##", "##.#.##", "##.#.##", "......."]),
    ('p', [".......", ".......", "######.", "##...##", "##...##", "######.", "##.....", "##....."]),
    ('q', [".......", ".......", ".######", "##...##", "##...##", ".######", ".....##", ".....##"]),
    ('w', [".......", ".......", "##...##", "##...##", "##.#.##", "##.#.##", ".##.##.", "......."]),
    ('y', [".......", ".......", "##...##", "##...##", "##...##", ".######", ".....##", ".#####."]),
];

/// Width of a sheet glyph (cell columns 1..7).
const SHEET_COLS: usize = 7;
/// Rows of a NORMAL glyph.
const SHEET_ROWS: usize = 9;

/// Parses a glyph sheet: 96 glyphs of [`SHEET_ROWS`] rows, bit `i` = sheet column `i`.
fn parse_sheet(sheet: &str) -> Vec<[u8; SHEET_ROWS]> {
    let rows: Vec<&str> = sheet.lines().filter(|l| !l.is_empty() && !l.starts_with(';')).collect();
    assert_eq!(rows.len(), GLYPHS / 8 * SHEET_ROWS, "glyph sheet must have 12 bands of 9 rows");
    let mut glyphs = vec![[0u8; SHEET_ROWS]; GLYPHS];
    for (r, line) in rows.iter().enumerate() {
        let cells: Vec<&str> = line.split(' ').collect();
        assert_eq!(cells.len(), 8, "glyph sheet row {r}: 8 glyphs per band");
        for (k, cell) in cells.iter().enumerate() {
            assert_eq!(cell.len(), SHEET_COLS, "glyph sheet row {r}: glyphs are {SHEET_COLS} columns wide");
            for (x, ch) in cell.bytes().enumerate() {
                match ch {
                    b'#' => glyphs[r / SHEET_ROWS * 8 + k][r % SHEET_ROWS] |= 1 << x,
                    b'.' => {}
                    _ => panic!("glyph sheet row {r}: unexpected {:?}", ch as char),
                }
            }
        }
    }
    glyphs
}

fn parse_rows<const N: usize>(rows: &[&str; N]) -> [u8; N] {
    let mut out = [0u8; N];
    for (y, row) in rows.iter().enumerate() {
        assert_eq!(row.len(), SHEET_COLS, "override rows are {SHEET_COLS} columns wide");
        for (x, ch) in row.bytes().enumerate() {
            if ch == b'#' {
                out[y] |= 1 << x;
            }
        }
    }
    out
}

/// Bold row: every run of pixels grows one pixel to the right, unless that would close a 1-px gap
/// (so `m`, `#`, ... keep their counters) or leave the 7 sheet columns.
fn embolden(row: u8) -> u8 {
    let on = |x: usize| x < SHEET_COLS && row & (1 << x) != 0;
    let mut out = row;
    for x in 0..SHEET_COLS - 1 {
        if on(x) && !on(x + 1) && !on(x + 2) {
            out |= 1 << (x + 1);
        }
    }
    out
}

/// Scale2x / EPX of a sheet glyph: 14 columns x 18 rows, bit `i` = column `i`.
fn scale2x(src: &[u8; SHEET_ROWS]) -> [u16; 2 * SHEET_ROWS] {
    let px = |x: isize, y: isize| -> bool {
        x >= 0 && y >= 0 && (x as usize) < SHEET_COLS && (y as usize) < SHEET_ROWS && src[y as usize] & (1 << x) != 0
    };
    let mut out = [0u16; 2 * SHEET_ROWS];
    for y in 0..SHEET_ROWS as isize {
        for x in 0..SHEET_COLS as isize {
            let p = px(x, y);
            let (a, b, c, d) = (px(x, y - 1), px(x + 1, y), px(x - 1, y), px(x, y + 1));
            let e = [
                if c == a && c != d && a != b { a } else { p },
                if a == b && a != c && b != d { b } else { p },
                if d == c && d != b && c != a { c } else { p },
                if b == d && b != a && d != c { d } else { p },
            ];
            for (i, on) in e.into_iter().enumerate() {
                if on {
                    out[2 * y as usize + i / 2] |= 1 << (2 * x as usize + i % 2);
                }
            }
        }
    }
    out
}

/// Bitmap of one of EV3 Studio's own fallback fonts (0 normal, 1 bold, 2 large, 3 tiny) in the
/// firmware layout described in the module docs: (width, height, bytes). For tools that draw
/// the same text outside the simulator (the replay page of the fishing-dx repository).
pub fn fallback_bitmap(font: usize) -> (i16, i16, Vec<u8>) {
    let f = &fallback().f[font.min(3)];
    (f.width, f.height, f.bits.clone())
}

/// The original fallback fonts (same cell sizes as the brick fonts), see the module docs.
pub fn fallback() -> Fonts {
    let sheet = parse_sheet(NORMAL_SHEET);
    let mut normal = Font::empty(8, 9);
    let mut small = Font::empty(8, 8);
    let mut large = Font::empty(16, 16);
    let mut tiny = Font::empty(5, 7);
    for (g, rows) in sheet.iter().enumerate() {
        let bold: [u8; 8] = match BOLD_OVERRIDES.iter().find(|(c, _)| *c as usize == g + FONT_FIRST as usize) {
            Some((_, art)) => parse_rows(art),
            None => std::array::from_fn(|y| if y < 7 { embolden(rows[y]) } else { embolden(rows[7] | rows[8]) }),
        };
        let big = scale2x(rows);
        for x in 0..SHEET_COLS {
            for (y, row) in rows.iter().enumerate() {
                if row & (1 << x) != 0 {
                    normal.set(g, x + 1, y);
                }
            }
            for (y, row) in bold.iter().enumerate() {
                if row & (1 << x) != 0 {
                    small.set(g, x + 1, y);
                }
            }
        }
        // caps 14 px; the 4 descender rows (source rows 7..8) are ORed pairwise into 2
        for (y, row) in big.iter().enumerate() {
            let ly = if y < 14 { y } else { 14 + (y - 14) / 2 };
            for x in 0..2 * SHEET_COLS {
                if row & (1 << x) != 0 {
                    large.set(g, x + 1, ly);
                }
            }
        }
        for (y, row) in GLYPHS_5X7[g].iter().enumerate() {
            for x in 0..5 {
                if row & (0x10 >> x) != 0 {
                    tiny.set(g, x, y);
                }
            }
        }
    }
    Fonts { f: [normal, small, large, tiny] }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pixels of `ch` in `font` (cell rows x columns; columns beyond the font width included so
    /// stray bits are caught).
    fn glyph(font: &Font, ch: u8) -> Vec<Vec<bool>> {
        let c = (ch as i16 - FONT_FIRST) as usize;
        let bpc = font.bytes_per_char();
        (0..font.height as usize)
            .map(|y| {
                let base = (c / 16) * font.height as usize * font.stride() + y * font.stride() + (c % 16) * bpc;
                (0..bpc * 8).map(|x| font.byte((base + x / 8) as i32) & (1 << (x % 8)) != 0).collect()
            })
            .collect()
    }

    fn count(px: &[Vec<bool>]) -> usize {
        px.iter().flatten().filter(|p| **p).count()
    }

    #[test]
    fn sheet_parses() {
        let s = parse_sheet(NORMAL_SHEET);
        assert_eq!(s.len(), GLYPHS);
        assert!(s[0].iter().all(|r| *r == 0), "space is empty");
        for (c, art) in BOLD_OVERRIDES {
            assert!((0x21..=0x7E).contains(&(*c as u32)), "{c:?}");
            assert_eq!(parse_rows(art).len(), 8);
        }
    }

    #[test]
    fn every_glyph_has_pixels_inside_its_cell() {
        let fonts = fallback();
        for (i, font) in fonts.f.iter().enumerate() {
            let (w, h) = FONT_SIZES[i];
            assert_eq!((font.width, font.height), (w, h));
            assert_eq!(font.bits.len(), font.bytes_per_char() * 16 * h as usize * GLYPH_ROWS);
            assert_eq!(count(&glyph(font, b' ')), 0, "font {i}: space");
            for ch in 0x21u8..=0x7E {
                let px = glyph(font, ch);
                assert!(count(&px) > 0, "font {i}: {:?} is empty", ch as char);
                for row in &px {
                    assert!(row[w as usize..].iter().all(|p| !p), "font {i}: {:?} outside its cell", ch as char);
                }
            }
            assert!(count(&glyph(font, 0x7F)) > 0, "font {i}: DEL placeholder");
        }
    }

    #[test]
    fn neighbours_never_touch() {
        let fonts = fallback();
        for (i, font) in fonts.f.iter().take(3).enumerate() {
            for ch in 0x20u8..=0x7F {
                let px = glyph(font, ch);
                assert!(px.iter().all(|r| !r[0]), "font {i}: {:?} uses column 0", ch as char);
                if i == 2 {
                    assert!(px.iter().all(|r| !r[15]), "large {:?} uses column 15", ch as char);
                }
            }
        }
    }

    #[test]
    fn metrics_of_the_original_designs() {
        let f = fallback();
        let rows_used = |font: &Font, ch: u8| -> Vec<usize> {
            glyph(font, ch).iter().enumerate().filter(|(_, r)| r.iter().any(|p| *p)).map(|(y, _)| y).collect()
        };
        let cols_used = |font: &Font, ch: u8| -> usize {
            (0..font.width as usize).filter(|&x| glyph(font, ch).iter().any(|r| r[x])).count()
        };
        // NORMAL: caps 7 rows from the top, descenders down to row 8, wide glyphs 7 columns
        assert_eq!(rows_used(&f.f[0], b'H'), (0..7).collect::<Vec<_>>());
        assert_eq!(rows_used(&f.f[0], b'x'), (2..7).collect::<Vec<_>>());
        assert_eq!(*rows_used(&f.f[0], b'g').last().unwrap(), 8);
        assert_eq!(cols_used(&f.f[0], b'M'), 7);
        assert_eq!(cols_used(&f.f[0], b'O'), 6);
        // bold: vertical strokes are 2 px, the 'm' keeps its counters, descenders in row 7
        let h = glyph(&f.f[1], b'H');
        assert!(h[0][1] && h[0][2] && !h[0][3] && h[0][6] && h[0][7]);
        assert_eq!(*rows_used(&f.f[1], b'g').last().unwrap(), 7);
        assert!(glyph(&f.f[1], b'm')[4].iter().filter(|p| !**p).count() >= 3);
        // large: 14-px caps, 2-px descenders, 12/14 px wide, smoothed diagonals (no 2x2 steps)
        assert_eq!(rows_used(&f.f[2], b'H'), (0..14).collect::<Vec<_>>());
        assert_eq!(*rows_used(&f.f[2], b'g').last().unwrap(), 15);
        assert_eq!(cols_used(&f.f[2], b'O'), 12);
        assert_eq!(cols_used(&f.f[2], b'W'), 14);
        let slash = glyph(&f.f[2], b'/');
        let widths: Vec<usize> = slash.iter().take(14).map(|r| r.iter().filter(|p| **p).count()).collect();
        assert!(widths.iter().all(|&n| n <= 3), "EPX keeps the diagonal thin: {widths:?}");
        // tiny keeps the 5x7 design
        assert_eq!(rows_used(&f.f[3], b'H'), (0..7).collect::<Vec<_>>());
        assert_eq!(cols_used(&f.f[3], b'H'), 5);
    }

    /// Renders `fonts` (16 x 6 glyph grid each, grey cell lines) and a sample line, scaled `s` times.
    fn preview(fonts: &[&Font], sample: &[u8], s: usize) -> (usize, usize, Vec<u8>) {
        let cell = |f: &Font| (f.width as usize + 1, f.height as usize + 1);
        let width = fonts.iter().map(|f| (16 * cell(f).0).max(sample.len() * f.width as usize)).max().unwrap_or(0) * s + 2 * s;
        let height = fonts.iter().map(|f| (6 * cell(f).1 + f.height as usize + 4) * s).sum::<usize>() + s;
        let mut img = vec![255u8; width * height];
        let mut put = |x: usize, y: usize, v: u8| {
            for dy in 0..s {
                for dx in 0..s {
                    let (px, py) = (x * s + dx + s, y * s + dy + s);
                    if px < width && py < height {
                        img[py * width + px] = v;
                    }
                }
            }
        };
        let mut oy = 0;
        for font in fonts {
            let (cw, ch) = cell(font);
            let mut draw = |x0: usize, y0: usize, c: u8| {
                for (y, row) in glyph(font, c).iter().enumerate() {
                    for (x, on) in row.iter().enumerate().take(font.width as usize) {
                        if *on {
                            put(x0 + x, y0 + y, 0);
                        }
                    }
                }
            };
            for c in 0..GLYPHS {
                draw((c % 16) * cw, oy + (c / 16) * ch, c as u8 + FONT_FIRST as u8);
            }
            for (i, b) in sample.iter().enumerate() {
                draw(i * font.width as usize, oy + 6 * ch + 1, *b);
            }
            for c in 0..GLYPHS {
                let (gx, gy) = ((c % 16) * cw, oy + (c / 16) * ch);
                for x in 0..cw {
                    put(gx + x, gy + ch - 1, 200);
                }
                for y in 0..ch {
                    put(gx + cw - 1, gy + y, 200);
                }
            }
            oy += 6 * ch + font.height as usize + 4;
        }
        (width, height, img)
    }

    fn write_png(name: &str, (width, height, img): (usize, usize, Vec<u8>)) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target").join(name);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let file = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width as u32, height as u32);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&img).unwrap();
    }

    /// Writes target/font-preview.png (all four fallback fonts, 3x) and target/font-preview-<n>.png
    /// (one font, 5x) for checking legibility by eye. Not committed (target/ is ignored).
    #[test]
    fn write_preview_png() {
        let fonts = fallback();
        let sample: &[u8] = b"Hello, EV3! Speed: -42% gyro=90 {x} jumpy@&$#";
        let all: Vec<&Font> = fonts.f.iter().collect();
        let (_, _, img) = preview(&all, sample, 3);
        assert!(img.contains(&0));
        write_png("font-preview.png", preview(&all, sample, 3));
        for (i, f) in fonts.f.iter().enumerate() {
            write_png(&format!("font-preview-{i}.png"), preview(&[f], &sample[..if i == 2 { 16 } else { 32 }], if i == 2 { 4 } else { 8 }));
        }
    }
}
