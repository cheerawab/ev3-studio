//! 178x128 monochrome LCD in the firmware's memory layout (`LCD` struct: 23 bytes per row,
//! pixel x in bit `x % 8` of byte `x >> 3`) and the d_lcd.c drawing primitives, re-implemented
//! with the same integer (`DATA16`) arithmetic so the output is pixel-identical.

use crate::font::{Font, FONT_FIRST, FONT_HORZ, FONT_LAST};
use serde::{Deserialize, Serialize};

pub const LCD_WIDTH: usize = 178;
pub const LCD_HEIGHT: usize = 128;
const STRIDE: i32 = 23; // (LCD_WIDTH + 7) >> 3
pub const LCD_BUFFER_SIZE: usize = 23 * 128;

/// Upper bound of pixels a single line may visit (protects against the endless loops the
/// firmware's 16-bit arithmetic can produce with absurd coordinates).
const MAX_LINE_STEPS: u32 = 140_000;

/// An LCD frame (draw buffer or displayed buffer).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lcd {
    bytes: Vec<u8>,
}

impl Default for Lcd {
    fn default() -> Self {
        Lcd::new()
    }
}

impl std::fmt::Debug for Lcd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Lcd({} pixels on)", self.count_on())
    }
}

impl Lcd {
    pub fn new() -> Lcd {
        Lcd { bytes: vec![0; LCD_BUFFER_SIZE] }
    }

    pub fn width(&self) -> usize {
        LCD_WIDTH
    }

    pub fn height(&self) -> usize {
        LCD_HEIGHT
    }

    /// Pixel state (true = black). Outside the screen = false.
    pub fn pixel(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= LCD_WIDTH as i32 || y >= LCD_HEIGHT as i32 {
            return false;
        }
        self.bytes[((x >> 3) + y * STRIDE) as usize] & (1 << (x % 8)) != 0
    }

    /// Number of black pixels.
    pub fn count_on(&self) -> usize {
        self.count_in(0, 0, LCD_WIDTH as i32, LCD_HEIGHT as i32)
    }

    /// Number of black pixels in the rectangle `x..x+w`, `y..y+h`.
    pub fn count_in(&self, x: i32, y: i32, w: i32, h: i32) -> usize {
        let mut n = 0;
        for yy in y..y + h {
            for xx in x..x + w {
                if self.pixel(xx, yy) {
                    n += 1;
                }
            }
        }
        n
    }

    /// Raw frame bytes (firmware layout, 23 bytes per row).
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Text picture: `#` = black, `.` = white, one line per pixel row.
    pub fn to_ascii(&self) -> String {
        let mut s = String::with_capacity((LCD_WIDTH + 1) * LCD_HEIGHT);
        for y in 0..LCD_HEIGHT as i32 {
            for x in 0..LCD_WIDTH as i32 {
                s.push(if self.pixel(x, y) { '#' } else { '.' });
            }
            s.push('\n');
        }
        s
    }

    /// PNG image (8-bit grey, black pixels on white), every pixel `scale` x `scale`.
    pub fn to_png(&self, scale: u32) -> Vec<u8> {
        let scale = scale.clamp(1, 32) as usize;
        let (w, h) = (LCD_WIDTH * scale, LCD_HEIGHT * scale);
        let mut data = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                data[y * w + x] = if self.pixel((x / scale) as i32, (y / scale) as i32) { 0 } else { 255 };
            }
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Eight);
            let ok = match enc.write_header() {
                Ok(mut wr) => wr.write_image_data(&data).is_ok(),
                Err(_) => false,
            };
            if !ok {
                return Vec::new();
            }
        }
        out
    }

    // ---------------------------------------------------------------- d_lcd.c primitives
    // `ops` counts touched pixels / bytes for the drawing cost model.

    pub(crate) fn clear(&mut self) {
        self.bytes.iter_mut().for_each(|b| *b = 0);
    }

    pub(crate) fn byte_mut(&mut self, i: usize) -> Option<&mut u8> {
        self.bytes.get_mut(i)
    }

    /// dLcdDrawPixel
    pub(crate) fn draw_pixel(&mut self, ops: &mut u64, color: i8, x0: i16, y0: i16) {
        *ops += 1;
        if x0 >= 0 && (x0 as usize) < LCD_WIDTH && y0 >= 0 && (y0 as usize) < LCD_HEIGHT {
            let i = ((x0 as i32 >> 3) + y0 as i32 * STRIDE) as usize;
            if color != 0 {
                self.bytes[i] |= 1 << (x0 % 8);
            } else {
                self.bytes[i] &= !(1 << (x0 % 8));
            }
        }
    }

    /// dLcdInversePixel
    fn inverse_pixel(&mut self, ops: &mut u64, x0: i16, y0: i16) {
        *ops += 1;
        if x0 >= 0 && (x0 as usize) < LCD_WIDTH && y0 >= 0 && (y0 as usize) < LCD_HEIGHT {
            let i = ((x0 as i32 >> 3) + y0 as i32 * STRIDE) as usize;
            self.bytes[i] ^= 1 << (x0 % 8);
        }
    }

    /// dLcdDrawLine (Bresenham with DATA16 variables).
    pub(crate) fn draw_line(&mut self, ops: &mut u64, color: i8, x0: i16, y0: i16, x1: i16, y1: i16) {
        self.line_impl(ops, color, x0, y0, x1, y1, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn line_impl(&mut self, ops: &mut u64, color: i8, mut x0: i16, mut y0: i16, x1: i16, y1: i16, dots: Option<(i16, i16)>) {
        let (xlen, xinc) = if x0 < x1 { ((x1 as i32 - x0 as i32) as i16, 1i16) } else { ((x0 as i32 - x1 as i32) as i16, -1i16) };
        let (ylen, yinc) = if y0 < y1 { ((y1 as i32 - y0 as i32) as i16, 1i16) } else { ((y0 as i32 - y1 as i32) as i16, -1i16) };
        let mut diff: i16 = (xlen as i32 - ylen as i32) as i16;
        self.draw_pixel(ops, color, x0, y0);
        let mut count: i16 = 1;
        let mut steps = 0u32;
        while x0 != x1 || y0 != y1 {
            steps += 1;
            if steps > MAX_LINE_STEPS {
                break;
            }
            let tmp: i16 = ((diff as i32) << 1) as i16;
            if (tmp as i32) > -(ylen as i32) {
                diff = (diff as i32 - ylen as i32) as i16;
                x0 = (x0 as i32 + xinc as i32) as i16;
            }
            if (tmp as i32) < xlen as i32 {
                diff = (diff as i32 + xlen as i32) as i16;
                y0 = (y0 as i32 + yinc as i32) as i16;
            }
            match dots {
                None => self.draw_pixel(ops, color, x0, y0),
                Some((on, off)) => {
                    // dLcdDrawDotLine
                    let period = on as i32 + off as i32;
                    if (count as i32) < period {
                        if count < on {
                            self.draw_pixel(ops, color, x0, y0);
                        } else {
                            self.draw_pixel(ops, (1 - color as i32) as i8, x0, y0);
                        }
                    }
                    count = (count as i32 + 1) as i16;
                    if count as i32 >= period {
                        count = 0;
                    }
                }
            }
        }
    }

    /// dLcdDrawDotLine
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_dot_line(&mut self, ops: &mut u64, color: i8, x0: i16, y0: i16, x1: i16, y1: i16, on: i16, off: i16) {
        if x0 != x1 && y0 != y1 {
            self.draw_line(ops, color, x0, y0, x1, y1);
        } else {
            self.line_impl(ops, color, x0, y0, x1, y1, Some((on, off)));
        }
    }

    /// dLcdPlotPoints
    fn plot_points(&mut self, ops: &mut u64, color: i8, x0: i16, y0: i16, x1: i32, y1: i32) {
        let (x0, y0) = (x0 as i32, y0 as i32);
        for (dx, dy) in [(x1, y1), (-x1, y1), (x1, -y1), (-x1, -y1), (y1, x1), (-y1, x1), (y1, -x1), (-y1, -x1)] {
            self.draw_pixel(ops, color, (x0 + dx) as i16, (y0 + dy) as i16);
        }
    }

    /// dLcdDrawCircle
    pub(crate) fn draw_circle(&mut self, ops: &mut u64, color: i8, x0: i16, y0: i16, r: i16) {
        let mut x: i32 = 0;
        let mut y: i32 = r as i32;
        let mut p: i32 = 3 - 2 * r as i32;
        while x < y {
            self.plot_points(ops, color, x0, y0, x, y);
            if p < 0 {
                p += 4 * x + 6;
            } else {
                p += 4 * (x - y) + 10;
                y -= 1;
            }
            x += 1;
        }
        self.plot_points(ops, color, x0, y0, x, y);
    }

    /// dLcdPlotLines
    fn plot_lines(&mut self, ops: &mut u64, color: i8, x0: i16, y0: i16, x1: i32, y1: i32) {
        let (x0, y0) = (x0 as i32, y0 as i32);
        let l = |a: i32| a as i16;
        self.draw_line(ops, color, l(x0 - x1), l(y0 + y1), l(x0 + x1), l(y0 + y1));
        self.draw_line(ops, color, l(x0 - x1), l(y0 - y1), l(x0 + x1), l(y0 - y1));
        self.draw_line(ops, color, l(x0 - y1), l(y0 + x1), l(x0 + y1), l(y0 + x1));
        self.draw_line(ops, color, l(x0 - y1), l(y0 - x1), l(x0 + y1), l(y0 - x1));
    }

    /// dLcdDrawFilledCircle
    pub(crate) fn draw_filled_circle(&mut self, ops: &mut u64, color: i8, x0: i16, y0: i16, r: i16) {
        let mut x: i32 = 0;
        let mut y: i32 = r as i32;
        let mut p: i32 = 3 - 2 * r as i32;
        while x < y {
            self.plot_lines(ops, color, x0, y0, x, y);
            if p < 0 {
                p += 4 * x + 6;
            } else {
                p += 4 * (x - y) + 10;
                y -= 1;
            }
            x += 1;
        }
        self.plot_lines(ops, color, x0, y0, x, y);
    }

    /// dLcdRect
    pub(crate) fn rect(&mut self, ops: &mut u64, color: i8, x0: i16, y0: i16, x1: i16, y1: i16) {
        let x1 = (x1 as i32 - 1) as i16;
        let y1 = (y1 as i32 - 1) as i16;
        let a = |p: i16, q: i16| (p as i32 + q as i32) as i16;
        self.draw_line(ops, color, x0, y0, a(x0, x1), y0);
        self.draw_line(ops, color, a(x0, x1), y0, a(x0, x1), a(y0, y1));
        self.draw_line(ops, color, a(x0, x1), a(y0, y1), x0, a(y0, y1));
        self.draw_line(ops, color, x0, a(y0, y1), x0, y0);
    }

    /// dLcdFillRect
    pub(crate) fn fill_rect(&mut self, ops: &mut u64, color: i8, x0: i16, y0: i16, x1: i16, y1: i16) {
        let max_x = (x0 as i32 + x1 as i32) as i16;
        let max_y = (y0 as i32 + y1 as i32) as i16;
        let mut y = y0;
        while y < max_y {
            let mut x = x0;
            while x < max_x {
                self.draw_pixel(ops, color, x, y);
                x += 1;
            }
            y += 1;
        }
    }

    /// dLcdInverseRect
    pub(crate) fn inverse_rect(&mut self, ops: &mut u64, x0: i16, y0: i16, x1: i16, y1: i16) {
        let max_x = (x0 as i32 + x1 as i32) as i16;
        let max_y = (y0 as i32 + y1 as i32) as i16;
        let mut y = y0;
        while y < max_y {
            let mut x = x0;
            while x < max_x {
                self.inverse_pixel(ops, x, y);
                x += 1;
            }
            y += 1;
        }
    }

    /// dLcdScroll
    pub(crate) fn scroll(&mut self, ops: &mut u64, y0: i16) {
        let y0 = y0.clamp(0, LCD_HEIGHT as i16) as usize;
        let s = STRIDE as usize;
        self.bytes.copy_within(s * y0.., 0);
        let start = (LCD_HEIGHT - y0) * s;
        self.bytes[start..].iter_mut().for_each(|b| *b = 0);
        *ops += LCD_BUFFER_SIZE as u64;
    }

    /// dLcdDrawChar
    pub(crate) fn draw_char(&mut self, ops: &mut u64, color: i8, x0: i16, y0: i16, font: &Font, ch: i8) {
        let w = font.width;
        let mut h = font.height;
        let c = ch as i16;
        if !(FONT_FIRST..=FONT_LAST).contains(&c) {
            return;
        }
        let c = c - FONT_FIRST;
        let bpc = (w + 7) / 8;
        let mut char_idx: i16 = (c % FONT_HORZ) * bpc;
        char_idx += (c / FONT_HORZ) * bpc * h * FONT_HORZ;
        if w % 8 == 0 && x0 % 8 == 0 {
            // font aligned: whole bytes are copied (on and off pixels)
            let x0 = (x0 >> 3) << 3;
            let mut lcd_idx: i16 = ((x0 as i32 >> 3) + y0 as i32 * STRIDE) as i16;
            while h != 0 {
                let mut t: i16 = 0;
                loop {
                    // `LcdByteIndex < sizeof(LCD)` compares a DATA16 with size_t
                    if lcd_idx >= 0 && (lcd_idx as usize) < LCD_BUFFER_SIZE {
                        let src = font.byte(char_idx as i32 + t as i32);
                        if let Some(b) = self.byte_mut((lcd_idx as i32 + t as i32) as usize) {
                            *b = if color != 0 { src } else { !src };
                        }
                    }
                    *ops += 8;
                    t += 1;
                    if t >= w / 8 {
                        break;
                    }
                }
                char_idx = (char_idx as i32 + (w as i32 * FONT_HORZ as i32) / 8) as i16;
                lcd_idx = (lcd_idx as i32 + STRIDE) as i16;
                h -= 1;
            }
        } else {
            let max_x = (x0 as i32 + w as i32) as i16;
            let mut y0 = y0;
            for _ in 0..h {
                let mut tx = x0;
                for x in 0..bpc {
                    let mut byte = font.byte(char_idx as i32 + x as i32);
                    let mut t = 0;
                    while t < 8 && tx < max_x {
                        let on = byte & 1 != 0;
                        let col = if color != 0 { on as i8 } else { (!on) as i8 };
                        self.draw_pixel(ops, col, tx, y0);
                        byte >>= 1;
                        tx += 1;
                        t += 1;
                    }
                }
                y0 = (y0 as i32 + 1) as i16;
                char_idx = (char_idx as i32 + bpc as i32 * FONT_HORZ as i32) as i16;
            }
        }
    }

    /// dLcdDrawText
    pub(crate) fn draw_text(&mut self, ops: &mut u64, color: i8, mut x0: i16, y0: i16, font: &Font, text: &[u8]) {
        for &b in text {
            if b == 0 {
                break;
            }
            if (x0 as i32) < LCD_WIDTH as i32 - font.width as i32 {
                self.draw_char(ops, color, x0, y0, font, b as i8);
                x0 = (x0 as i32 + font.width as i32) as i16;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_and_rect_pixel_counts() {
        let mut l = Lcd::new();
        let mut ops = 0;
        l.draw_line(&mut ops, 1, 0, 0, 10, 0);
        assert_eq!(l.count_on(), 11);
        let mut l = Lcd::new();
        l.rect(&mut ops, 1, 10, 10, 20, 10);
        // outline of a 20x10 rectangle
        assert_eq!(l.count_on(), 2 * 20 + 2 * 10 - 4);
        assert!(l.pixel(10, 10) && l.pixel(29, 19) && !l.pixel(30, 19));
        let mut l = Lcd::new();
        l.fill_rect(&mut ops, 1, -5, -5, 10, 10);
        assert_eq!(l.count_on(), 25);
    }

    #[test]
    fn diagonal_line() {
        let mut l = Lcd::new();
        let mut ops = 0;
        l.draw_line(&mut ops, 1, 0, 0, 5, 5);
        assert_eq!(l.count_on(), 6);
        for i in 0..6 {
            assert!(l.pixel(i, i));
        }
    }

    #[test]
    fn png_is_png() {
        let l = Lcd::new();
        let p = l.to_png(2);
        assert_eq!(&p[1..4], b"PNG");
    }
}
