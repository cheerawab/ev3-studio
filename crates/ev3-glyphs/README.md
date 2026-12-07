# ev3-glyphs

Pixel glyphs for screen text the EV3 brick's own fonts cannot show (they only have ASCII):
about 9,000 Traditional Chinese characters, bopomofo, kana, full-width punctuation and accented
letters, 11×11 pixels in a 12×12 cell.

- `glyph(c)` → bitmap + advance; `Glyph::rects()` → the glyph as a few filled rectangles (what
  the compiler turns into `UI_DRAW FILLRECT`); `text_width`.
- `assets/glyphs.bin` is built by `tools/glyph_font/build.py` from the font Cubic 11 and is
  licensed under the SIL Open Font License 1.1: see `assets/README.md` and `assets/OFL.txt`.
  `NOTICE` and `LICENSE` carry that text into every program that links the table (the GUI
  shows it in Settings → About).
