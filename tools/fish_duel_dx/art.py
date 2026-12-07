"""Pixel art of Fish Duel DX and the code generator that turns it into EV3 Studio draw calls.

The EV3 Studio language has no bitmaps, so every sprite is drawn with horizontal lines
(one `screen.line` per run of black pixels). Art characters:

  #  black
  T  black, part of the tail (moved up/down by the `w` parameter: tail wag)
  o  white pixel inside the shape (drawn after the black pass)
  e  black pixel inside a white area (drawn last)
  .  transparent

Movable sprites become `def name(x, y, d)` (d = 1 faces right, -1 faces left; the art faces
right) or `def name(x, y, d, w)` when the art has a tail. Their rows are calls of four small
helper blocks (HELPERS), which keeps the program short in the block view. Static art becomes
a `def name()` with absolute coordinates (one bytecode instruction per row on the brick).
"""


def _rows(art):
    rows = [r for r in art.strip("\n").split("\n")]
    w = max(len(r) for r in rows)
    return [r.ljust(w, ".") for r in rows]


def _runs(cells):
    """[(c0, c1)] of consecutive True cells."""
    out, start = [], None
    for i, v in enumerate(list(cells) + [False]):
        if v and start is None:
            start = i
        elif not v and start is not None:
            out.append((start, i - 1))
            start = None
    return out


def _ex(base, off, mul=None):
    if off == 0:
        return base
    sign = "+" if off > 0 else "-"
    a = abs(off)
    if mul:
        return f"{base} {sign} {mul}" if a == 1 else f"{base} {sign} {a} * {mul}"
    return f"{base} {sign} {a}"


def _segments(rows, chars, vertical_ok=True):
    """Cover the cells whose char is in `chars` with horizontal runs (or vertical ones when
    that needs fewer draw calls). Returns [(c0, r0, c1, r1, tail)]."""
    h, w = len(rows), len(rows[0])
    hor = []
    for r in range(h):
        for tail in (False, True):
            cells = [rows[r][c] in chars and (rows[r][c] == "T") == tail for c in range(w)]
            hor += [(a, r, b, r, tail) for a, b in _runs(cells)]
    ver = []
    for c in range(w):
        cells = [rows[r][c] in chars for r in range(h)]
        ver += [(c, a, c, b, False) for a, b in _runs(cells)]
    return ver if vertical_ok and len(ver) < len(hor) else hor


# Blocks shared by all movable sprites. A sprite sets sx, sy (position), sd (1 looks right,
# -1 looks left) and sw (tail offset), then lists its rows.
HELPERS = """
# ---- pixel art (generated from tools/fish_duel_dx/art.py). A picture is a list of rows:
# hl = black row from column a to b in row r, counted from the picture's position (sx, sy);
# sd = 1 looks right, -1 looks left. tl = row of the tail (moves with sw),
# hw = white row, vw = white column from row r to row s.
def hl(a, b, r):
    screen.line(sx + a * sd, sy + r, sx + b * sd, sy + r)

def tl(a, b, r):
    screen.line(sx + a * sd, sy + r + sw, sx + b * sd, sy + r + sw)

def hw(a, b, r):
    screen.line(sx + a * sd, sy + r, sx + b * sd, sy + r, invert=True)

def vw(a, r, s):
    screen.line(sx + a * sd, sy + r, sx + a * sd, sy + s, invert=True)
""".strip("\n").split("\n")


def sprite(name, art, cx, cy):
    """Movable sprite: `def name(x, y, d[, w])`, (cx, cy) is the art cell drawn at (x, y)."""
    rows = _rows(art)
    wag = any("T" in r for r in rows)
    out = [f"def {name}(x, y, d{', w' if wag else ''}):", "    sx = x", "    sy = y", "    sd = d"]
    if wag:
        out.append("    sw = w")
    for c0, r0, c1, _, tail in _segments(rows, "#Toe", vertical_ok=False):
        out.append(f"    {'tl' if tail else 'hl'}({c0 - cx}, {c1 - cx}, {r0 - cy})")
    for c0, r0, c1, r1, _ in _segments(rows, "oe"):
        if c0 == c1 and r0 != r1:
            out.append(f"    vw({c0 - cx}, {r0 - cy}, {r1 - cy})")
        else:
            out.append(f"    hw({c0 - cx}, {c1 - cx}, {r0 - cy})")
    for c0, r0, c1, _, _ in _segments(rows, "e", vertical_ok=False):
        out.append(f"    hl({c0 - cx}, {c1 - cx}, {r0 - cy})")
    return out


def static(name, art, x0, y0):
    """Static art: `def name()` with absolute coordinates, top-left cell at (x0, y0)."""
    rows = _rows(art)
    out = [f"def {name}():"]

    def emit(chars, invert):
        for c0, r0, c1, r1, _ in _segments(rows, chars):
            inv = ", invert=True" if invert else ""
            if (c0, r0) == (c1, r1):
                out.append(f"    screen.pixel({x0 + c0}, {y0 + r0}{inv})")
            else:
                out.append(f"    screen.line({x0 + c0}, {y0 + r0}, {x0 + c1}, {y0 + r1}{inv})")

    emit("#Toe", False)
    emit("oe", True)
    emit("e", False)
    return out


def mounds(spec, width, height):
    """Art of rock mounds: spec = [(centre x, [half width of the bottom row, next row up, ...])]."""
    grid = [["."] * width for _ in range(height)]
    for cx, hws in spec:
        for k, hw_ in enumerate(hws):
            for c in range(max(cx - hw_, 0), min(cx + hw_, width - 1) + 1):
                grid[height - 1 - k][c] = "#"
    return "\n".join("".join(r) for r in grid)


def size(art):
    rows = _rows(art)
    return len(rows[0]), len(rows)


# ---------------------------------------------------------------------------------- fish
# All fish face right; the tail (T) is on the left.

SMALL = """
T....####..
TT.#####o#.
.TT########
TT.#######.
T....####..
"""

MEDIUM = """
.........###.......
T......#######.....
TT...###########...
TTT.#####o###oo##..
.TTT####o####oo####
..TT####o##########
.TTT####o########..
TTT.#####o#######..
TT...###########...
T......#######.....
.........##........
"""

BIG = """
...............####............
.............#######...........
T.........##############.......
TT.....####################....
TTT...#######################..
TTTT.##############o#####oo###.
.TTTT#############o######oe####
..TTT############o#############
.TTTT############o############.
TTTT.#############o###########.
TTT...#######################..
TT.....####################....
T.........##############.......
.............######............
...............###.............
"""

GOLD = """
TT.......###.....
TTT....#######...
TTTT..##ooooo###.
.TTTT#oooooooeo##
..TTT#oooooooooo#
.TTTT#ooooooooo##
TTTT..##ooooo###.
TTT....#######...
TT.......###.....
"""

SHARK = """
......................##......................
.....................###......................
....................####......................
T..................#####......................
TT................######......................
TTT..........##########################.......
TTTT......#################################...
.TTTT...#####################o#o#o####oo####..
..TTTT#######################o#o#o####oe#####.
...TTT#######################o#o#o############
..TTTT########################################
.TTTT...############################ooooooooo.
TTTT......##########################o#o#o#o#..
TTT..........#####################............
TT................#####.......................
T..................####.......................
....................###.......................
"""

HOOK = """
..#..
..#..
..#..
..#..
#.#..
#.#..
.#...
"""

# ---------------------------------------------------------------------------------- scenery

# Boat with two anglers back to back, 66 x 21, top-left at (56, 11).
BOAT = """
................................##................................
................................#####.............................
................................######............................
................................#####.............................
..........####..................##..................####..........
.........######.................##.................######.........
........########................##................########........
..........####..................##..................####..........
..........####..................##..................####..........
.........#####..................##..................#####.........
.......#######..................##..................#######.......
......##.#####..................##..................#####.##......
.........#####..................##..................#####.........
.........######.................##.................######.........
##################################################################
.################################################################.
..##oooooooooooooooooooooooooooooooooooooooooooooooooooooooooo##..
...############################################################...
....##########################################################....
.....########################################################.....
......######################################################......
"""

# Rocks on the sea bed, 178 x 5, top-left at (0, 114); the ground itself is a row of text.
ROCKS = mounds(
    [(15, [11, 9, 7, 5, 2]), (34, [4, 2]), (50, [2, 1]), (66, [8, 6, 3]), (86, [4, 2]), (110, [12, 10, 8, 5, 2]), (136, [6, 4, 1]), (161, [10, 8, 5, 2])],
    178,
    5,
)

TROPHY = """
.##.#########.##.
#..###########..#
#..###########..#
#..###o#######..#
.#.###o#######.#.
..####o#######...
...##########....
....########.....
.....######......
......####.......
.......##........
.......##........
.....######......
....########.....
....########.....
"""
