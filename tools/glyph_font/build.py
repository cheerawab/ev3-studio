#!/usr/bin/env python3
"""Builds crates/ev3-glyphs/assets/glyphs.bin: the bitmaps EV3 Studio uses to draw Chinese
(and other non-ASCII) text on the EV3 screen, whose own fonts only have ASCII.

Source font: 俐方體11號 / Cubic 11 (https://github.com/ACh-K/Cubic-11), SIL Open Font License 1.1,
an 11x11 pixel font for Traditional Chinese. The TTF is downloaded once into
reference/cubic11/ (not committed) and checked against the pinned hash.

    pip install pillow fonttools
    python3 tools/glyph_font/build.py

File format (little endian):
    "EV3G", version 1, rows 14, cols 13, 0
    u32 count
    count x u16   code points, ascending (BMP only, no ASCII)
    count x u8    low 7 bits: advance in pixels; bit 7: full-width glyph
    count x 23    bitmap, bit (row * 13 + col), least significant bit first

A bitmap is the glyph as the font renders it at 12 px: column 0 is the pen position and row 0
the top of the line. Full-width glyphs (ink in columns 1..11, rows 1..11) were made for a 13 px
advance; they are stored with advance 12 and the full-width flag, which tells the drawing code
to place column 1 at the text position (the usual 12 px cell of 11 px Chinese pixel fonts).
"""
import hashlib
import pathlib
import struct
import sys
import urllib.request

from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
COMMIT = "4c566f7d6cc5c05ee360fe9cff56b5da1fcafd4d"
URL = f"https://raw.githubusercontent.com/ACh-K/Cubic-11/{COMMIT}/fonts/ttf/Cubic_11.ttf"
SHA256 = "0193f5f033612496df6b45ee92ac3b335bc6a5a24ff95da55ca87b33e57dcf62"
TTF = ROOT / "reference" / "cubic11" / "Cubic_11.ttf"
OUT = ROOT / "crates" / "ev3-glyphs" / "assets" / "glyphs.bin"
ROWS, COLS = 14, 13
PAD = 4


def font_file():
    if not TTF.exists():
        TTF.parent.mkdir(parents=True, exist_ok=True)
        print(f"downloading {URL}")
        urllib.request.urlretrieve(URL, TTF)
    digest = hashlib.sha256(TTF.read_bytes()).hexdigest()
    if digest != SHA256:
        sys.exit(f"{TTF}: unexpected sha256 {digest}")
    return TTF


def main():
    path = font_file()
    tt = TTFont(path)
    cmap = tt.getBestCmap()
    hmtx = tt["hmtx"]
    assert tt["head"].unitsPerEm == 1200, "expected 100 font units per pixel at 12 px"
    font = ImageFont.truetype(str(path), 12)
    glyphs = []
    clipped = []
    for cp in sorted(cmap):
        if cp < 0x80 or cp > 0xFFFF:
            continue
        adv = round(hmtx[cmap[cp]][0] / 100)
        if adv <= 0:
            continue  # combining marks
        im = Image.new("1", (COLS + 2 * PAD, ROWS + 2 * PAD), 0)
        ImageDraw.Draw(im).text((PAD, PAD), chr(cp), font=font, fill=1, anchor="la")
        px = im.load()
        assert px is not None
        bits = 0
        lost = False
        for y in range(im.height):
            for x in range(im.width):
                if not px[x, y]:
                    continue
                c, r = x - PAD, y - PAD
                if 0 <= c < COLS and 0 <= r < ROWS:
                    bits |= 1 << (r * COLS + c)
                else:
                    lost = True
        if lost:
            clipped.append(chr(cp))
        full = adv == 13
        glyphs.append((cp, (12 if full else adv) | (0x80 if full else 0), bits))
    nbytes = (ROWS * COLS + 7) // 8
    out = bytearray(b"EV3G" + bytes([1, ROWS, COLS, 0]) + struct.pack("<I", len(glyphs)))
    for cp, _, _ in glyphs:
        out += struct.pack("<H", cp)
    for _, m, _ in glyphs:
        out.append(m)
    for _, _, bits in glyphs:
        out += bits.to_bytes(nbytes, "little")
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_bytes(out)
    han = sum(1 for cp, _, _ in glyphs if 0x4E00 <= cp <= 0x9FFF)
    print(f"wrote {OUT.relative_to(ROOT)}: {len(glyphs)} glyphs ({han} Chinese characters), {len(out)} bytes")
    if clipped:
        print(f"{len(clipped)} glyphs lost pixels outside {COLS}x{ROWS}: {''.join(clipped)}")


if __name__ == "__main__":
    main()
