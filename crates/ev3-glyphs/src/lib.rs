//! Pixel glyphs for text the EV3 brick cannot show with its own fonts.
//!
//! The firmware fonts only contain the characters 0x20..=0x7F. For everything else (Chinese,
//! kana, bopomofo, full-width punctuation, accented letters, a few symbols) EV3 Studio draws the
//! character itself: the compiler looks the glyph up here and emits drawing instructions.
//!
//! The bitmaps come from the 11x11 pixel font Cubic 11 (SIL Open Font License 1.1, see
//! `assets/README.md`). A Chinese character takes a 12 x 12 pixel cell: 11 pixels of ink and one
//! pixel of space to the right and below.

/// Rows of a glyph bitmap.
pub const ROWS: usize = 14;
/// Columns of a glyph bitmap.
pub const COLS: usize = 13;
/// Height of a line of glyphs in pixels (at scale 1).
pub const LINE_HEIGHT: i32 = 12;
/// Bitmap row that is drawn at the text position's y (row 0 is one pixel above: only a few
/// accented capitals use it).
pub const TOP_ROW: i32 = 1;
/// Advance of a full-width glyph (a Chinese character) in pixels.
pub const FULL_WIDTH: i32 = 12;

/// Where the glyphs come from. Programs that carry the glyph table show this with [`LICENSE`].
pub const NOTICE: &str = "The Chinese pixel glyphs are converted from the font 俐方體11號 / Cubic 11 \
(https://github.com/ACh-K/Cubic-11), Copyright (c) 2022-2025 ACh, Copyright (c) 2022 Cubic 11 Project Authors, \
derived from JF Dot M+H 12 (Copyright (c) 2005 M+ FONTS PROJECT) and M+ BITMAP FONTS (Copyright (C) 2002-2004 COZ). \
They are licensed under the SIL Open Font License, Version 1.1.";

/// The licence text shipped with the font (its notices and the SIL Open Font License 1.1).
pub const LICENSE: &str = include_str!("../assets/OFL.txt");

static DATA: &[u8] = include_bytes!("../assets/glyphs.bin");
const HEADER: usize = 12;
const BITMAP_BYTES: usize = (ROWS * COLS).div_ceil(8);

/// One glyph. `rows[r]` bit `c` is the pixel in column `c` of row `r`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    /// Distance to the next character in pixels.
    pub advance: u8,
    /// Full-width glyph (Chinese character, full-width punctuation ...): bitmap column 1 is
    /// drawn at the text position. Other glyphs start at column 0.
    pub full_width: bool,
    pub rows: [u16; ROWS],
}

/// A filled rectangle of a glyph, relative to the position of the text (top-left of the cell).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

fn count() -> usize {
    u32::from_le_bytes([DATA[8], DATA[9], DATA[10], DATA[11]]) as usize
}

/// Number of glyphs in the table.
pub fn len() -> usize {
    count()
}

/// True for characters the brick fonts do not have (everything outside ASCII).
pub fn needs_glyph(c: char) -> bool {
    !c.is_ascii()
}

fn index_of(c: char) -> Option<usize> {
    let cp = u16::try_from(c as u32).ok()?;
    let n = count();
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let v = u16::from_le_bytes([DATA[HEADER + 2 * mid], DATA[HEADER + 2 * mid + 1]]);
        match v.cmp(&cp) {
            std::cmp::Ordering::Equal => return Some(mid),
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
        }
    }
    None
}

/// Is there a glyph for `c`?
pub fn has_glyph(c: char) -> bool {
    index_of(c).is_some()
}

/// The glyph of `c`, if the table has one.
pub fn glyph(c: char) -> Option<Glyph> {
    let i = index_of(c)?;
    let n = count();
    let m = DATA[HEADER + 2 * n + i];
    let bits = &DATA[HEADER + 3 * n + BITMAP_BYTES * i..][..BITMAP_BYTES];
    let mut rows = [0u16; ROWS];
    for (r, row) in rows.iter_mut().enumerate() {
        for c in 0..COLS {
            let b = r * COLS + c;
            if bits[b / 8] >> (b % 8) & 1 != 0 {
                *row |= 1 << c;
            }
        }
    }
    Some(Glyph { advance: m & 0x7F, full_width: m & 0x80 != 0, rows })
}

/// The box drawn for a character without a glyph.
pub fn missing_glyph() -> Glyph {
    let mut rows = [0u16; ROWS];
    for (r, row) in rows.iter_mut().enumerate().skip(1).take(11) {
        *row = if r == 1 || r == 11 { 0b1111_1111_1110 } else { 0b1000_0000_0010 };
    }
    Glyph { advance: FULL_WIDTH as u8, full_width: true, rows }
}

/// The glyph of `c`, or the "missing" box.
pub fn glyph_or_box(c: char) -> Glyph {
    glyph(c).unwrap_or_else(missing_glyph)
}

/// Width of `text` in pixels when its non-ASCII characters are drawn as glyphs (`scale` 1 or 2)
/// and every ASCII character takes `ascii_width` pixels.
pub fn text_width(text: &str, ascii_width: i32, scale: i32) -> i32 {
    text.chars().map(|c| if needs_glyph(c) { glyph_or_box(c).advance as i32 * scale } else { ascii_width }).sum()
}

impl Glyph {
    pub fn pixel(&self, col: usize, row: usize) -> bool {
        row < ROWS && col < COLS && self.rows[row] >> col & 1 != 0
    }

    /// Bitmap column drawn at the text position's x.
    pub fn left_col(&self) -> i32 {
        self.full_width as i32
    }

    /// Is the pixel at (`x`, `y`) relative to the text position set? (scale 1)
    pub fn pixel_at(&self, x: i32, y: i32) -> bool {
        let (c, r) = (x + self.left_col(), y + TOP_ROW);
        c >= 0 && r >= 0 && self.pixel(c as usize, r as usize)
    }

    /// Covers the glyph with few filled rectangles (they may overlap), positions relative to
    /// the text position at scale 1. Greedy: always the rectangle that covers the most pixels
    /// not covered yet.
    pub fn rects(&self) -> Vec<Rect> {
        let mut left = [[false; COLS]; ROWS];
        let mut todo = 0;
        for (r, row) in left.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell = self.pixel(c, r);
                todo += *cell as u32;
            }
        }
        let mut out = vec![];
        while todo > 0 {
            // prefix sums of the pixels still to cover
            let mut sum = [[0u32; COLS + 1]; ROWS + 1];
            for r in 0..ROWS {
                for c in 0..COLS {
                    sum[r + 1][c + 1] = sum[r][c + 1] + sum[r + 1][c] - sum[r][c] + left[r][c] as u32;
                }
            }
            let mut best = (0u32, 0usize, 0usize, 0usize, 0usize);
            for r0 in 0..ROWS {
                for c0 in 0..COLS {
                    if !self.pixel(c0, r0) {
                        continue;
                    }
                    let mut w = COLS - c0;
                    for r1 in r0..ROWS {
                        // widest run of ink starting at c0 that all rows r0..=r1 share
                        let mut run = 0;
                        while run < w && self.pixel(c0 + run, r1) {
                            run += 1;
                        }
                        w = run;
                        if w == 0 {
                            break;
                        }
                        let gain = sum[r1 + 1][c0 + w] + sum[r0][c0] - sum[r0][c0 + w] - sum[r1 + 1][c0];
                        if gain > best.0 {
                            best = (gain, c0, r0, w, r1 - r0 + 1);
                        }
                    }
                }
            }
            let (gain, c0, r0, w, h) = best;
            for row in left.iter_mut().skip(r0).take(h) {
                for cell in row.iter_mut().skip(c0).take(w) {
                    *cell = false;
                }
            }
            todo -= gain;
            out.push(Rect { x: c0 as i32 - self.left_col(), y: r0 as i32 - TOP_ROW, w: w as i32, h: h as i32 });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art(g: &Glyph) -> String {
        (0..ROWS).map(|r| (0..COLS).map(|c| if g.pixel(c, r) { '#' } else { '.' }).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn table_is_sorted_and_complete() {
        assert_eq!(&DATA[..4], b"EV3G");
        assert_eq!((DATA[4], DATA[5] as usize, DATA[6] as usize), (1, ROWS, COLS));
        let n = len();
        assert_eq!(DATA.len(), HEADER + n * (3 + BITMAP_BYTES));
        assert!(n > 9000, "{n} glyphs");
        let cps: Vec<u16> = (0..n).map(|i| u16::from_le_bytes([DATA[HEADER + 2 * i], DATA[HEADER + 2 * i + 1]])).collect();
        assert!(cps.windows(2).all(|w| w[0] < w[1]), "code points ascending");
        assert!(cps[0] >= 0x80, "no ASCII in the table");
    }

    #[test]
    fn chinese_characters_are_11_pixels_in_a_12_pixel_cell() {
        let g = glyph('國').unwrap();
        assert!(g.full_width && g.advance == 12);
        // the outer frame of 國: ink in bitmap columns 1..=11 and rows 1..=11
        let expect = "\
.............
.###########.
.#.....#.#.#.
.###########.
.#.....#...#.
.#.###.#.#.#.
.#.#.#.#.#.#.
.#.###..#..#.
.#......#..#.
.#.###.#.#.#.
.#....#..#.#.
.###########.
.............
.............";
        assert_eq!(art(&g), expect, "\n{}", art(&g));
        assert!(g.pixel_at(0, 0) && g.pixel_at(10, 10) && !g.pixel_at(11, 0) && !g.pixel_at(0, 11));
        for c in "釣魚對決時間到玩家勝利，。！？「」ㄅあア".chars() {
            assert!(has_glyph(c), "{c}");
            assert_eq!(glyph(c).unwrap().advance, 12, "{c}");
        }
    }

    #[test]
    fn licence_travels_with_the_table() {
        assert!(LICENSE.contains("SIL OPEN FONT LICENSE Version 1.1") && LICENSE.contains("M+ FONTS PROJECT"));
        assert!(NOTICE.contains("Cubic 11") && NOTICE.contains("SIL Open Font License"));
    }

    #[test]
    fn other_characters() {
        assert!(!needs_glyph('A') && needs_glyph('é') && needs_glyph('魚'));
        assert!(glyph('A').is_none(), "ASCII is drawn by the brick font");
        let e = glyph('é').unwrap();
        assert!(!e.full_width && e.advance < 12, "{e:?}");
        assert!(glyph('\u{1F600}').is_none() && glyph('\u{E000}').is_none());
        let b = glyph_or_box('\u{E000}');
        assert_eq!(b, missing_glyph());
        assert!(b.pixel_at(0, 0) && b.pixel_at(10, 10) && !b.pixel_at(5, 5));
        // the ideographic space has no ink but its width
        let sp = glyph('\u{3000}').unwrap();
        assert!(sp.rows.iter().all(|r| *r == 0) && sp.advance == 12);
        assert_eq!(text_width("魚 x2", 8, 1), 12 + 3 * 8);
        assert_eq!(text_width("釣魚", 16, 2), 48);
    }

    #[test]
    fn rects_cover_exactly_the_ink() {
        let mut total = 0;
        let mut most = 0;
        let sample = "釣魚對決時間到玩家勝利平手按中鍵開始最高分鬱龜國，。！一é★";
        for ch in sample.chars() {
            let g = glyph(ch).unwrap();
            let rects = g.rects();
            let mut got = [[false; COLS]; ROWS];
            for r in &rects {
                assert!(r.w > 0 && r.h > 0);
                for y in r.y..r.y + r.h {
                    for x in r.x..r.x + r.w {
                        assert!(g.pixel_at(x, y), "{ch}: rect {r:?} covers a blank pixel");
                        got[(y + TOP_ROW) as usize][(x + g.left_col()) as usize] = true;
                    }
                }
            }
            for (r, row) in got.iter().enumerate() {
                for (c, v) in row.iter().enumerate() {
                    assert_eq!(*v, g.pixel(c, r), "{ch}: pixel ({c}, {r})");
                }
            }
            total += rects.len();
            most = most.max(rects.len());
        }
        let n = sample.chars().count();
        // far fewer draw calls than pixels: about a dozen rectangles per Chinese character
        assert!(total / n <= 20 && most <= 45, "average {} rects, most {most}", total / n);
        assert_eq!(glyph('一').unwrap().rects().len(), 1);
        assert!(glyph('\u{3000}').unwrap().rects().is_empty());
    }
}
