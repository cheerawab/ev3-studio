#!/usr/bin/env python3
"""Builds examples/fish_duel_dx.ev3s from game.ev3s.in (the program) and art.py (the pixel art).

    python3 tools/fish_duel_dx/build.py

The art blocks are inserted at the `#@ART` line and the QR code tables (qr.py, qr10.py) at `#@QRVARS` and `#@QXVARS`, the replay recorder (replay.ev3s.in) at `#@REPLAY`,
then `ev3s fmt --write` puts the file into the canonical layout that EV3 Studio shows. The
generated parts of the replay web page (site/replay/*.gen.js, webpage.py) are written too.
"""
import pathlib
import subprocess
import sys
import zlib

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(HERE))
import art  # noqa: E402
import qr  # noqa: E402
import qr10  # noqa: E402
import replay  # noqa: E402
import webpage  # noqa: E402

OUT = ROOT / "examples" / "fish_duel_dx.ev3s"

# What a full replay records, in this order (game.ev3s.in reads rp_v[0..3] after rp_sample()).
CHANNELS = [
    replay.reel("motor.B.degrees", 3),
    replay.reel("motor.C.degrees", 3),
    replay.switch("touch(1).pressed"),
    replay.switch("touch(2).pressed"),
]


def art_blocks():
    out = list(art.HELPERS)
    out += art.sprite("fish_s", art.SMALL, 5, 2)
    out += art.sprite("fish_m", art.MEDIUM, 9, 5)
    out += art.sprite("fish_l", art.BIG, 15, 7)
    out += art.sprite("fish_g", art.GOLD, 8, 4)
    out += art.sprite("shark", art.SHARK, 23, 9)
    out += art.sprite("hook", art.HOOK, 2, 0)
    out += art.sprite("trophy", art.TROPHY, 8, 0)
    out += art.static("boat", art.BOAT, 56, 11)
    out += art.static("rocks", art.ROCKS, 0, 114)
    out += [""] + qr.base_block()
    out += [""] + qr10.base_block()
    return "\n".join(out)


def main():
    src = (HERE / "game.ev3s.in").read_text(encoding="utf-8")
    assert all(mark in src for mark in ("#@ART", "#@QRVARS", "#@QXVARS", "#@RPVARS", "#@REPLAY"))
    src = src.replace("#@RPVARS", "\n".join(replay.variables(CHANNELS)))
    src = src.replace("#@QRVARS", "\n".join(qr.variables())).replace("#@QXVARS", "\n".join(qr10.variables()))
    src = src.replace("#@ART", art_blocks()).replace("#@REPLAY", replay.insert((HERE / "replay.ev3s.in").read_text(encoding="utf-8"), CHANNELS))
    # the number of this program: the replay page finds the program by it
    assert src.count("var rp_prog = 0\n") == 1
    number = zlib.crc32(src.encode("utf-8")) % 65536
    src = src.replace("var rp_prog = 0\n", f"var rp_prog = {number}\n")
    OUT.write_text(src, encoding="utf-8")
    ev3s = ROOT / "target" / "debug" / "ev3s"
    cmd = [str(ev3s)] if ev3s.exists() else ["cargo", "run", "-q", "-p", "ev3s", "--"]
    for args in (["check", str(OUT)], ["fmt", "--write", str(OUT)]):
        r = subprocess.run(cmd + args, cwd=ROOT, capture_output=True, text=True)
        print(r.stdout.strip() or r.stderr.strip())
        if r.returncode != 0:
            sys.exit(r.returncode)
    print(f"wrote {OUT.relative_to(ROOT)} ({len(OUT.read_text().splitlines())} lines)")
    # the replay page draws with the same blocks ...
    webpage.main()
    # ... and plays full replays with the program itself (only the current version is kept;
    # put older ones back from git if bricks with them are still around)
    programs = ROOT / "site" / "replay" / "programs"
    for old in programs.glob("*.*"):
        old.unlink()
    r = subprocess.run(["cargo", "run", "-q", "-p", "ev3s", "--example", "replay_pack", "--", str(OUT), str(programs)], cwd=ROOT, capture_output=True, text=True)
    print(r.stdout.strip() or r.stderr.strip())
    if r.returncode != 0:
        sys.exit(r.returncode)


if __name__ == "__main__":
    main()
