"""The big QR code of Fish Duel DX's full replay (recorded moves, several pages): tables for the
game and a reference encoder for the tests.

    version 10 (57 x 57 modules, drawn 2 x 2 pixels each = 114 pixels), error correction L,
    mask pattern 0, four Reed-Solomon blocks (68, 68, 69, 69 data codewords, 18 error
    correction codewords each), 274 data codewords in all.

    content = PREFIX (byte mode) + 334 characters 0-9 A-Z (alphanumeric mode)

That fills the code exactly. The 334 characters are 167 pairs, each a number written with two
base-36 digits. replay.py says what the numbers mean.

On the brick (replay.ev3s.in) the work is the same as for the small code (qr.py): pair values
into the data codewords, Reed-Solomon per block, codewords of the blocks in turns, then a walk
through the data squares.
"""

import qr
from qr import ALNUM, EXP, LOG, PREFIX, gmul  # noqa: F401

VERSION = 10
SIZE = 17 + 4 * VERSION
PAIRS = 167
BLOCKS = [68, 68, 69, 69]
DATA_CW = sum(BLOCKS)
EC_CW = 18
ALIGN = [6, 28, 50]
MASK = 0
SCALE = 2
X0 = 7
Y0 = 7

GEN = qr.generator(EC_CW)
assert all(GEN)


def rs(data):
    rem = [0] * EC_CW
    for d in data:
        f = d ^ rem[0]
        rem = [rem[j + 1] ^ gmul(f, GEN[j]) for j in range(EC_CW - 1)] + [gmul(f, GEN[EC_CW - 1])]
    return rem


def header_bits():
    bits = [0, 1, 0, 0] + [int(b) for b in f"{len(PREFIX):016b}"]
    for ch in PREFIX.encode("ascii"):
        bits += [int(b) for b in f"{ch:08b}"]
    bits += [0, 0, 1, 0] + [int(b) for b in f"{2 * PAIRS:011b}"]
    return bits


PAYLOAD_BIT = len(header_bits())
assert PAYLOAD_BIT + 11 * PAIRS == 8 * DATA_CW, "fills the code exactly"
HEAD_CW = (PAYLOAD_BIT + 7) // 8


def data_codewords(pairs):
    assert len(pairs) == PAIRS and all(0 <= v < 1296 for v in pairs)
    bits = header_bits()
    for v in pairs:
        bits += [int(b) for b in f"{(v // 36) * 45 + v % 36:011b}"]
    return [int("".join(map(str, bits[i : i + 8])), 2) for i in range(0, len(bits), 8)]


def text_of(pairs):
    return PREFIX + "".join(ALNUM[v // 36] + ALNUM[v % 36] for v in pairs)


def final_codewords(pairs):
    """Data codewords of the blocks in turns, then their error correction codewords in turns."""
    data = data_codewords(pairs)
    blocks, s = [], 0
    for n in BLOCKS:
        blocks.append(data[s : s + n])
        s += n
    ecs = [rs(b) for b in blocks]
    out = []
    for i in range(max(BLOCKS)):
        out += [b[i] for b in blocks if i < len(b)]
    for i in range(EC_CW):
        out += [e[i] for e in ecs]
    return out


def function_modules():
    """{(row, col): dark} of everything that is not data."""
    m = {}

    def finder(r0, c0):
        for r in range(-1, 8):
            for c in range(-1, 8):
                rr, cc = r0 + r, c0 + c
                if 0 <= rr < SIZE and 0 <= cc < SIZE:
                    ring = max(abs(r - 3), abs(c - 3))
                    m[rr, cc] = ring <= 1 or ring == 3

    finder(0, 0)
    finder(0, SIZE - 7)
    finder(SIZE - 7, 0)
    for i in range(8, SIZE - 8):
        m[6, i] = m[i, 6] = i % 2 == 0
    for ar in ALIGN:
        for ac in ALIGN:
            if (ar, ac) in ((6, 6), (6, ALIGN[-1]), (ALIGN[-1], 6)):
                continue
            for r in range(-2, 3):
                for c in range(-2, 3):
                    m[ar + r, ac + c] = max(abs(r), abs(c)) != 1
    m[SIZE - 8, 8] = True
    # format information: level L (01) + mask, BCH(15, 5), XOR 101010000010010
    data = (0b01 << 3) | MASK
    rem = data << 10
    for i in range(14, 9, -1):
        if rem >> i & 1:
            rem ^= 0x537 << (i - 10)
    fmt = ((data << 10) | rem) ^ 0x5412
    bit = lambda i: bool(fmt >> i & 1)  # noqa: E731
    for i in range(6):
        m[i, 8] = bit(i)
    m[7, 8], m[8, 8], m[8, 7] = bit(6), bit(7), bit(8)
    for i in range(9, 15):
        m[8, 14 - i] = bit(i)
    for i in range(8):
        m[8, SIZE - 1 - i] = bit(i)
    for i in range(8, 15):
        m[SIZE - 15 + i, 8] = bit(i)
    # version information: BCH(18, 6)
    rem = VERSION << 12
    for i in range(17, 11, -1):
        if rem >> i & 1:
            rem ^= 0x1F25 << (i - 12)
    ver = (VERSION << 12) | rem
    for i in range(18):
        dark = bool(ver >> i & 1)
        m[i // 3, SIZE - 11 + i % 3] = dark
        m[SIZE - 11 + i % 3, i // 3] = dark
    return m


def is_function(r, c):
    """The test the game uses for "this square is not a data square"."""
    return (
        (r < 9 and (c < 9 or c > 48))
        or (r > 48 and c < 9)
        or r == 6
        or c == 6
        or ((r + 18) % 22 < 5 and (c + 18) % 22 < 5 and not (r < 9 and c > 40) and not (r > 40 and c < 9))
        or (r < 6 and 45 < c < 49)
        or (c < 6 and 45 < r < 49)
    )


FIXED = function_modules()
assert {(r, c) for r in range(SIZE) for c in range(SIZE) if is_function(r, c)} == set(FIXED)


def data_positions():
    out = []
    col = SIZE - 1
    up = True
    while col > 0:
        if col == 6:
            col -= 1
        rows = range(SIZE - 1, -1, -1) if up else range(SIZE)
        for r in rows:
            for c in (col, col - 1):
                if (r, c) not in FIXED:
                    out.append((r, c))
        up = not up
        col -= 2
    return out


POSITIONS = data_positions()
assert len(POSITIONS) == 8 * (DATA_CW + 4 * EC_CW), len(POSITIONS)
assert (PAYLOAD_BIT, HEAD_CW, DATA_CW, EC_CW, X0, Y0, SCALE) == (355, 45, 274, 18, 7, 7, 2), "replay.ev3s.in has these numbers written out"


def matrix(pairs):
    bits = [int(b) for w in final_codewords(pairs) for b in f"{w:08b}"]
    grid = [[False] * SIZE for _ in range(SIZE)]
    for (r, c), dark in FIXED.items():
        grid[r][c] = dark
    for (r, c), b in zip(POSITIONS, bits):
        grid[r][c] = bool(b) != ((r + c) % 2 == 0)
    return grid


# ------------------------------------------------------------------------------- for the brick
def variables():
    arr = lambda name, values, comment: [f"# {comment}", f"var {name} = [{', '.join(str(v) for v in values)}]"]  # noqa: E731
    out = ["# ---- big QR code of the full replay (numbers from tools/fish_duel_dx/qr10.py)"]
    out += arr("x_head", data_codewords([0] * PAIRS)[:HEAD_CW], "the first data codewords: the link's fixed part")
    out += arr("x_gl", [LOG[g] for g in GEN], "logarithms of the generator polynomial's coefficients")
    out += arr("x_rem", [0] * EC_CW, "remainder of the division (error correction codewords of one block)")
    out += ["# data codewords; all codewords in the order they are drawn", "var x_d = []", "var x_cw = []"]
    return out


def base_block():
    """`def qx_base()`: the squares that are the same in every code."""
    dark = {rc for rc, d in FIXED.items() if d}
    out = ["# the parts of the big QR code that never change", "def qx_base():"]
    done = set()
    for r in range(SIZE):
        for c in range(SIZE):
            if (r, c) not in dark or (r, c) in done:
                continue
            w = 1
            while (r, c + w) in dark and (r, c + w) not in done:
                w += 1
            h = 1
            while all((r + h, c + i) in dark and (r + h, c + i) not in done for i in range(w)):
                h += 1
            for i in range(w):
                for j in range(h):
                    done.add((r + j, c + i))
            out.append(f"    screen.rect({X0 + SCALE * c}, {Y0 + SCALE * r}, {SCALE * w}, {SCALE * h}, fill=True)")
    return out


if __name__ == "__main__":
    import random

    from qrcode import QRCode
    from qrcode.constants import ERROR_CORRECT_L
    from qrcode.util import QRData

    random.seed(2)
    for _ in range(20):
        pairs = [random.randrange(1296) for _ in range(PAIRS)]
        text = text_of(pairs)
        q = QRCode(version=VERSION, error_correction=ERROR_CORRECT_L, mask_pattern=MASK, border=0)
        q.add_data(QRData(PREFIX.encode(), mode=4))
        q.add_data(QRData(text[len(PREFIX) :].encode(), mode=2))
        q.make(fit=False)
        assert q.modules == matrix(pairs), "differs from the qrcode package"
    print(f"ok: version {VERSION}, {SIZE} modules, payload starts at bit {PAYLOAD_BIT}, {len(base_block()) - 2} fixed rectangles")
