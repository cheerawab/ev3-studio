#!/usr/bin/env python3
"""Builds examples/fish_duel_dx.ev3s from game.ev3s.in (the program) and art.py (the pixel art).

    python3 tools/fish_duel_dx/build.py

The art blocks are inserted at the `#@ART` line and the QR code tables (qr.py) at `#@QRVARS`,
then `ev3s fmt --write` puts the file into the canonical layout that EV3 Studio shows. The
generated parts of the replay web page (site/replay/*.gen.js, webpage.py) are written too.
"""
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(HERE))
import art  # noqa: E402
import qr  # noqa: E402
import webpage  # noqa: E402

OUT = ROOT / "examples" / "fish_duel_dx.ev3s"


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
    return "\n".join(out)


def main():
    src = (HERE / "game.ev3s.in").read_text(encoding="utf-8")
    assert "#@ART" in src and "#@QRVARS" in src
    src = src.replace("#@QRVARS", "\n".join(qr.variables())).replace("#@ART", art_blocks())
    OUT.write_text(src, encoding="utf-8")
    ev3s = ROOT / "target" / "debug" / "ev3s"
    cmd = [str(ev3s)] if ev3s.exists() else ["cargo", "run", "-q", "-p", "ev3s", "--"]
    for args in (["check", str(OUT)], ["fmt", "--write", str(OUT)]):
        r = subprocess.run(cmd + args, cwd=ROOT, capture_output=True, text=True)
        print(r.stdout.strip() or r.stderr.strip())
        if r.returncode != 0:
            sys.exit(r.returncode)
    print(f"wrote {OUT.relative_to(ROOT)} ({len(OUT.read_text().splitlines())} lines)")
    # the replay page draws with the same blocks
    webpage.main()


if __name__ == "__main__":
    main()
