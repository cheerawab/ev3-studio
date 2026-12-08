"""QR code of Fish Duel DX's replay link: the tables the game needs to make the code on the
brick, and a reference encoder for the tests.

The game shows one fixed kind of QR code, so everything that does not depend on the round is
worked out here and written into the program as number arrays:

    version 5 (37 x 37 modules, drawn 3 x 3 pixels each = 111 pixels), error correction L,
    mask pattern 0, one Reed-Solomon block: 108 data + 26 error correction codewords.

    content = PREFIX (byte mode) + 94 characters 0-9 A-Z (alphanumeric mode)

The 94 characters are 47 pairs, each a number 0..1295 written with two base-36 digits:

    pair 0, 1   score of P1, P2
    pair 2      45 * format + number of events; format 1, 3, 5 = a round of 60, 90, 30 s
    pair 3..46  events in the order they happened, unused ones 0:
                ((t * 7 + kind) * 2 + player), t = 0..91 (round time / round length * 92),
                kind 0-3 fish landed (small, striped, big, golden), 4 fish got away,
                5 fish eaten by the shark, 6 shark starts to cross (player = 0 swims right,
                1 swims left)

On the brick (game.ev3s.in): put the pair values into the data codewords (11 bits each), divide
by the generator polynomial (GF(256) through log/exp tables, XOR through a 16 x 16 table because
the language has no bit operations; the tables are worked out on the brick too), then walk
through the data squares and draw every bit.
"""

PREFIX = "https://cheerawab.github.io/ev3-studio/#"
PAIRS = 47
EVENTS = PAIRS - 3
TIME_STEPS = 92
FORMAT = 1

VERSION = 5
SIZE = 17 + 4 * VERSION
DATA_CW = 108
EC_CW = 26
MASK = 0
SCALE = 3
# top-left pixel of the code on the screen (178 x 128): 3 modules of white around it
X0 = 9
Y0 = 8

ALNUM = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:"

# ------------------------------------------------------------------------------- GF(256)
EXP = [0] * 255
LOG = [0] * 256
_x = 1
for _i in range(255):
    EXP[_i] = _x
    LOG[_x] = _i
    _x <<= 1
    if _x & 0x100:
        _x ^= 0x11D


def gmul(a, b):
    return 0 if a == 0 or b == 0 else EXP[(LOG[a] + LOG[b]) % 255]


def generator(n):
    """Coefficients of (x - a^0)...(x - a^(n-1)), highest power first, without the leading 1."""
    g = [1]
    for i in range(n):
        g = [a ^ gmul(b, EXP[i]) for a, b in zip(g + [0], [0] + g)]
    return g[1:]


GEN = generator(EC_CW)
assert all(GEN), "the brick code takes the logarithm of every coefficient"


def rs(data):
    rem = [0] * EC_CW
    for d in data:
        f = d ^ rem[0]
        rem = [rem[j + 1] ^ gmul(f, GEN[j]) for j in range(EC_CW - 1)] + [gmul(f, GEN[EC_CW - 1])]
    return rem


# ------------------------------------------------------------------------------- data bits
def header_bits():
    bits = [0, 1, 0, 0] + [int(b) for b in f"{len(PREFIX):08b}"]
    for ch in PREFIX.encode("ascii"):
        bits += [int(b) for b in f"{ch:08b}"]
    bits += [0, 0, 1, 0] + [int(b) for b in f"{2 * PAIRS:09b}"]
    return bits


PAYLOAD_BIT = len(header_bits())
assert PAYLOAD_BIT + 11 * PAIRS <= 8 * DATA_CW < PAYLOAD_BIT + 11 * PAIRS + 4, "fills the code exactly (short terminator)"


def codewords(bits):
    bits = bits + [0] * (8 * DATA_CW - len(bits))
    return [int("".join(map(str, bits[i : i + 8])), 2) for i in range(0, len(bits), 8)]


def data_codewords(pairs):
    """pairs: 47 numbers 0..1295."""
    assert len(pairs) == PAIRS and all(0 <= v < 1296 for v in pairs)
    bits = header_bits()
    for v in pairs:
        bits += [int(b) for b in f"{(v // 36) * 45 + v % 36:011b}"]
    return codewords(bits)


def text_of(pairs):
    return PREFIX + "".join(ALNUM[v // 36] + ALNUM[v % 36] for v in pairs)


# ------------------------------------------------------------------------------- modules
def function_modules():
    """{(row, col): dark} of everything that is not data: finders, separators, timing,
    alignment pattern, dark module, format information."""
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
    # version 5: one alignment pattern, centre (30, 30)
    for r in range(-2, 3):
        for c in range(-2, 3):
            m[30 + r, 30 + c] = max(abs(r), abs(c)) != 1
    m[SIZE - 8, 8] = True
    # format information: level L (01) + mask, BCH(15, 5), XOR 101010000010010
    data = (0b01 << 3) | MASK
    rem = data << 10
    for i in range(14, 9, -1):
        if rem >> i & 1:
            rem ^= 0x537 << (i - 10)
    fmt = ((data << 10) | rem) ^ 0x5412
    bit = lambda i: bool(fmt >> i & 1)
    for i in range(6):
        m[i, 8] = bit(i)
    m[7, 8], m[8, 8], m[8, 7] = bit(6), bit(7), bit(8)
    for i in range(9, 15):
        m[8, 14 - i] = bit(i)
    for i in range(8):
        m[8, SIZE - 1 - i] = bit(i)
    for i in range(8, 15):
        m[SIZE - 15 + i, 8] = bit(i)
    return m


def data_positions():
    """(row, col) of every data bit in placement order (zigzag from the bottom right)."""
    fixed = function_modules()
    out = []
    col = SIZE - 1
    up = True
    while col > 0:
        if col == 6:
            col -= 1
        rows = range(SIZE - 1, -1, -1) if up else range(SIZE)
        for r in rows:
            for c in (col, col - 1):
                if (r, c) not in fixed:
                    out.append((r, c))
        up = not up
        col -= 2
    return out


POSITIONS = data_positions()
assert len(POSITIONS) == 8 * (DATA_CW + EC_CW) + 7, len(POSITIONS)


def mask_bit(r, c):
    assert MASK == 0
    return (r + c) % 2 == 0


def matrix(pairs):
    """Reference: the finished code as rows of booleans."""
    data = data_codewords(pairs)
    cw = data + rs(data)
    bits = [int(b) for w in cw for b in f"{w:08b}"] + [0] * 7
    grid = [[False] * SIZE for _ in range(SIZE)]
    for (r, c), dark in function_modules().items():
        grid[r][c] = dark
    for (r, c), b in zip(POSITIONS, bits):
        grid[r][c] = bool(b) != mask_bit(r, c)
    return grid


# ------------------------------------------------------------------------------- for the brick
HEAD_CW = (PAYLOAD_BIT + 7) // 8


def is_function(r, c):
    """The test the game uses for "this square is not a data square" (version 5)."""
    return (r < 9 and (c < 9 or c > 28)) or (r > 28 and c < 9) or r == 6 or c == 6 or (27 < r < 33 and 27 < c < 33)


assert {(r, c) for r in range(SIZE) for c in range(SIZE) if is_function(r, c)} == set(function_modules())
assert (MASK, DATA_CW, EC_CW, PAYLOAD_BIT, HEAD_CW, X0, Y0, SCALE) == (0, 108, 26, 345, 44, 9, 8, 3), "game.ev3s.in has these numbers written out"


def _arr(name, values, comment):
    return [f"# {comment}", f"var {name} = [{', '.join(str(v) for v in values)}]"]


def variables():
    """`var` lines of the tables. The big ones (XOR, GF(256) powers and logarithms) are
    worked out on the brick, see qr_tables() in game.ev3s.in."""
    out = ["# ---- QR code of the replay link (numbers from tools/fish_duel_dx/qr.py)"]
    out += _arr("q_head", data_codewords([0] * PAIRS)[:HEAD_CW], "the first data codewords: the link's fixed part")
    out += _arr("q_gl", [LOG[g] for g in GEN], "logarithms of the generator polynomial's coefficients")
    out += _arr("q_bit", [128, 64, 32, 16, 8, 4, 2, 1], "value of bit 0..7 of a codeword, first bit first")
    out += _arr("q_rem", [0] * EC_CW, "remainder of the division (becomes the error correction codewords)")
    out += ["# data + error correction codewords; a XOR b; GF(256) powers of 2 and logarithms", "var q_cw = []", "var q_xor = []", "var q_exp = []", "var q_log = []"]
    return out


def base_block():
    """`def qr_base()`: the squares that are the same in every code."""
    dark = {rc for rc, d in function_modules().items() if d}
    out = ["# the parts of the QR code that never change", "def qr_base():"]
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
    # self-test against the `qrcode` package (pip install qrcode): same modules for the same
    # segments, level and mask
    import random

    from qrcode import QRCode
    from qrcode.constants import ERROR_CORRECT_L
    from qrcode.util import QRData

    rnd = random.Random(1)
    for _ in range(20):
        pairs = [rnd.randrange(1296) for _ in range(PAIRS)]
        text = text_of(pairs)
        q = QRCode(version=VERSION, error_correction=ERROR_CORRECT_L, mask_pattern=MASK, border=0)
        q.add_data(QRData(PREFIX.encode(), mode=4))  # byte mode
        q.add_data(QRData(text[len(PREFIX) :].encode(), mode=2))  # alphanumeric mode
        q.make(fit=False)
        assert q.modules == matrix(pairs), "differs from the qrcode package"
    print(f"ok: version {VERSION}, {SIZE} modules, payload starts at bit {PAYLOAD_BIT}, {len(base_block()) - 2} fixed rectangles")
