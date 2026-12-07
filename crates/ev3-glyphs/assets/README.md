# Glyph table (`glyphs.bin`)

`glyphs.bin` holds the bitmaps EV3 Studio uses to draw Chinese and other non-ASCII text on the
EV3 screen (the brick's own fonts only have the characters 0x20-0x7F).

It is a format conversion of the font **俐方體11號 / Cubic 11** by ACh-K
(<https://github.com/ACh-K/Cubic-11>, commit `4c566f7d6cc5c05ee360fe9cff56b5da1fcafd4d`,
release 1.500; the font's own version field reads 1.451), an 11x11 pixel font for Traditional Chinese that is itself derived from
M+ BITMAP FONTS / JF Dot M+H 12:

- Copyright (c) 2022-2025 ACh, Copyright (c) 2022 Cubic 11 Project Authors
- Copyright (c) 2005 M+ FONTS PROJECT
- Copyright (C) 2002-2004 COZ

The table is licensed under the **SIL Open Font License, Version 1.1** (see `OFL.txt` next to
this file), like the font it comes from. "Cubic" and "俐方體" are reserved font names of the
original project; this table is a modified version and does not use them as its name.

What was changed: every glyph outside ASCII (10,111 glyphs, 9,159 of them Chinese characters)
was rendered at 12 px without anti-aliasing and stored as a 13x14 bitmap; full-width glyphs are
set on a 12 px advance instead of 13. Nothing was redrawn. `tools/glyph_font/build.py` rebuilds
the file from the original TTF.

Programs compiled by EV3 Studio contain drawing instructions for the characters they show. The
Open Font License does not put any requirement on such programs ("documents created using the
Font Software").
