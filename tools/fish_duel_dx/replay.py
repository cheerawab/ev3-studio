"""Recorder for replays: the blocks that depend on which inputs a program records.

A program lists its inputs once (see build.py of the game):

    CHANNELS = [
        reel("motor.B.degrees", 3),      # only the turning counts; 3 degrees per step
        value("ultrasonic(4).cm", 1),    # a reading; 1 cm per step
        switch("touch(1).pressed"),      # anything that is true or false
        switch("button.up"),
    ]

Up to 8 channels. After `rp_sample()` the program finds, per channel in this order,
`rp_v[c]` = steps since the last tick (reel, value) or 0 / 1 (switch), and `rp_x[c]` = the
position in steps (the sum of all steps since `rp_start()`; a reading starts at 0 and catches
up by at most 60 steps per tick). The fixed blocks (bit writer, codes, QR code) are in
replay.ev3s.in; that file's head explains the recording. Nothing else in the recording, the
web page or the simulator knows about ports: the header lists the kind of every channel.
"""

MAX_CHANNELS = 8
#: codes in the recording's header
KIND = {"reel": 0, "value": 0, "switch": 1}


def reel(expr, step):
    """A motor turned by hand: steps of `step` degrees. `rp_resync()` (after a pause) forgets
    what was turned meanwhile."""
    return ("reel", expr, step)


def value(expr, step):
    """A number that is read (sensor value, motor position): steps of `step`."""
    return ("value", expr, step)


def switch(expr):
    """True / false. A short press between two ticks is not lost."""
    return ("switch", expr)


def header_bits(n):
    """format 4, program 16, seed 16, ticks 12, check 10, channels 4, then per channel
    kind 2 + stream length 10; padded to whole numbers of 10 bits."""
    bits = 62 + 12 * n
    return bits + (-bits) % 10


def variables(channels):
    n = len(channels)
    assert 1 <= n <= MAX_CHANNELS
    zeros = lambda k: "[" + ", ".join(["0"] * k) + "]"  # noqa: E731
    out = [
        "# ---- replay recorder (tools/fish_duel_dx/replay.py; the blocks rnd() ... rp_pack() below)",
        "# ticks of 0.1 s since rp_start(), and the clock that drives them",
        "var tk = 0",
        "var tk_off = 0",
        "var tk_lag = 0",
        "var tk_draw = 1",
        "var tk_skip = 0",
        "var rnd_x = 1",
        "# 0 = the players play and are recorded, 1 = the moves come from rp_log",
        "var rp_mode = 0",
        "# number of this program (build.py sets it), seed of the round, ticks recorded",
        "var rp_prog = 0",
        "var rp_seed = 0",
        "var rp_n = 0",
        "var rp_check = 0",
        "var rp_pages = 0",
        "var rp_page = 0",
        "var rp_show = 0",
        f"# the moves of a replay: {n} numbers per tick, in the order of the channels:",
    ]
    out += [f"#   {c}: {ch[0]} {ch[1]}" + (f", {ch[2]} per step" if ch[0] != "switch" else "") for c, ch in enumerate(channels)]
    out += [
        "var rp_log = []",
        "# per channel: this tick's steps (or 0 / 1), position in steps, reading at position 0,",
        "# switch seen pressed since the last tick, kind (0 = steps, 1 = switch)",
        f"var rp_v = {zeros(n)}",
        f"var rp_x = {zeros(n)}",
        f"var rp_o = {zeros(n)}",
        f"var rp_l = {zeros(n)}",
        f"var rp_kind = [{', '.join(str(KIND[ch[0]]) for ch in channels)}]",
        "var rp_p2 = [1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384]",
        f"# per stream (one per channel, then all together): bits not yet written, their number,",
        "# numbers written",
        f"var rp_acc = {zeros(n + 1)}",
        f"var rp_nb = {zeros(n + 1)}",
        f"var rp_len = {zeros(n + 1)}",
        "# per channel: last value, ticks without change, sum and number of the last changes",
        f"var rp_prev = {zeros(n)}",
        f"var rp_run = {zeros(n)}",
        f"var rp_a = {zeros(n)}",
        f"var rp_cn = {zeros(n)}",
    ]
    out += [f"var rp_s{c} = []" for c in range(n)]
    out += ["var rp_w = []"] + [f"var {v} = 0" for v in ("zi", "zw", "zq", "zb", "zk", "ze", "zc", "zn")]
    return out


def out_block(channels):
    n = len(channels)
    out = [f"# number w is added to stream c ({n} = rp_w)", "def rp_out(c, w):", "    zi = rp_len[c]", "    rp_len[c] = zi + 1"]
    for c in range(n + 1):
        arr = f"rp_s{c}" if c < n else "rp_w"
        out.append(("    if c == 0:" if c == 0 else f"    elif c == {c}:") if c < n else "    else:")
        out += [f"        if zi < len({arr}):", f"            {arr}[zi] = w", "        else:", f"            {arr}.append(w)"]
    return out


def rest_blocks(channels):
    n = len(channels)
    steps = [(c, ch) for c, ch in enumerate(channels) if ch[0] != "switch"]
    switches = [(c, ch) for c, ch in enumerate(channels) if ch[0] == "switch"]
    reels = [(c, ch) for c, ch in enumerate(channels) if ch[0] == "reel"]
    o = []
    o += [
        "# a new recording",
        "def rp_start():",
        "    zc = 0",
        f"    repeat {n + 1}:",
        "        rp_acc[zc] = 0",
        "        rp_nb[zc] = 0",
        "        rp_len[zc] = 0",
        "        zc = zc + 1",
        "    zc = 0",
        f"    repeat {n}:",
        "        rp_prev[zc] = 0",
        "        rp_run[zc] = 0",
        "        rp_a[zc] = 4",
        "        rp_cn[zc] = 1",
        "        rp_v[zc] = 0",
        "        rp_x[zc] = 0",
        "        rp_o[zc] = 0",
        "        zc = zc + 1",
    ]
    if reels:
        o += ["    # only the turning from now on counts", "    rp_resync()"]
    o += ["    rp_n = 0", "    rp_pages = 0", "    tk = 0", "    tk_off = 0", "    tk_skip = 0", "    timer(1).reset()", ""]
    if reels:
        # must stand before rp_start in the file? calls go to blocks defined anywhere
        pass
    o += ["# waits for the next tick (timer 1 is the clock); a short press of a switch in between is", "# not lost", "def tick():", "    tk = tk + 1"]
    o += [f"    rp_l[{c}] = 0" for c, _ in switches]
    o += ["    while timer(1) < tk * 0.1 + tk_off:"]
    if switches:
        o += ["        if rp_mode == 0:"]
        for c, ch in switches:
            o += [f"            if {ch[1]}:", f"                rp_l[{c}] = 1"]
    o += ["        wait 0.004"]
    o += [
        "    # a brick that cannot keep up shows every second picture; far behind, the clock gives way",
        "    tk_lag = timer(1) - tk * 0.1 - tk_off",
        "    if tk_lag > 0.3:",
        "        tk_off = tk_off + tk_lag",
        "    tk_draw = 1",
        "    if rp_mode == 0 and tk_lag > 0.05 and tk_skip == 0:",
        "        tk_draw = 0",
        "    tk_skip = 1 - tk_draw",
        "",
        "# the moves of this tick: rp_v (steps or 0 / 1 per channel), rp_x (positions)",
        "def rp_sample():",
        "    if rp_mode == 0:",
    ]
    for c, ch in enumerate(channels):
        if ch[0] == "switch":
            o += [f"        if {ch[1]}:", f"            rp_l[{c}] = 1", f"        rp_v[{c}] = rp_l[{c}]", f"        rp_switch({c}, rp_v[{c}])"]
        else:
            o += [f"        zc = floor({ch[1]} / {ch[2]}) - rp_o[{c}]", f"        rp_v[{c}] = min(max(zc - rp_x[{c}], -60), 60)", f"        rp_value({c}, rp_v[{c}])"]
    o += ["    else:", "        zc = 0", f"        repeat {n}:", f"            rp_v[zc] = rp_log[rp_n * {n} + zc]", "            zc = zc + 1"]
    o += [f"    rp_x[{c}] = rp_x[{c}] + rp_v[{c}]" for c, _ in steps]
    o += ["    rp_n = rp_n + 1", ""]
    o += ["# after a pause: the clock goes on from here" + (", and what was turned meanwhile does not count" if reels else ""), "def rp_resync():"]
    o += [f"    rp_o[{c}] = floor({ch[1]} / {ch[2]}) - rp_x[{c}]" for c, ch in reels]
    o += ["    tk_off = timer(1) - tk * 0.1", ""]
    o += [
        "# end of the round: the streams are closed. check = a number that says how the round ended",
        "# (from the scores, for example): the replay must come to the same one. Any number will",
        "# do; its whole part without the sign is used.",
        "def rp_finish(check):",
        "    rp_check = floor(abs(check)) % 1024",
        "    if rp_mode == 0:",
        "        zc = 0",
        f"        repeat {n}:",
        "            if rp_run[zc] > 0:",
        "                rp_eg(zc, rp_run[zc], 2)",
        "            if rp_nb[zc] > 0:",
        "                rp_bits(zc, 0, 10 - rp_nb[zc])",
        "            zc = zc + 1",
        "",
        "# header and streams -> rp_w, rp_pages",
        "def rp_pack():",
        f"    rp_acc[{n}] = 0",
        f"    rp_nb[{n}] = 0",
        f"    rp_len[{n}] = 0",
        f"    rp_bits({n}, 2, 4)",
        f"    rp_bits({n}, floor(rp_prog / 256), 8)",
        f"    rp_bits({n}, rp_prog % 256, 8)",
        f"    rp_bits({n}, floor(rp_seed / 256), 8)",
        f"    rp_bits({n}, rp_seed % 256, 8)",
        f"    rp_bits({n}, rp_n, 12)",
        f"    rp_bits({n}, rp_check, 10)",
        f"    rp_bits({n}, {n}, 4)",
    ]
    for c in range(n):
        o += [f"    rp_bits({n}, rp_kind[{c}], 2)", f"    rp_bits({n}, rp_len[{c}], 10)"]
    pad = header_bits(n) - 62 - 12 * n
    if pad:
        o += [f"    rp_bits({n}, 0, {pad})"]
    for c in range(n):
        o += ["    zc = 0", f"    zn = rp_len[{c}]", "    repeat zn:", f"        rp_out({n}, rp_s{c}[zc])", "        zc = zc + 1"]
    o += [f"    rp_pages = floor((rp_len[{n}] + 164) / 165)", ""]
    return o


def insert(template, channels, qr=True):
    """The text of replay.ev3s.in with the generated blocks put in. qr=False: without the
    blocks of the big QR code (they need the tables of qr.py and qr10.py)."""
    n = len(channels)
    assert all(mark in template for mark in ("#@RP_OUT", "#@RP_REST", "@ALL@", "# ---- big QR code"))
    if not qr:
        template = template[: template.index("# ---- big QR code")]
    return template.replace("#@RP_OUT", "\n".join(out_block(channels))).replace("#@RP_REST", "\n".join(rest_blocks(channels))).replace("@ALL@", str(n))


# ------------------------------------------------------------------------------- test program
DEMO_CHANNELS = [
    value("ultrasonic(4).cm", 2),
    reel("motor.A.degrees", 5),
    switch("button.up"),
    switch("touch(3).pressed"),
    value("color(1).reflected", 1),
]

DEMO = """# Test program for the replay recorder with other inputs than Fish Duel DX: distance, a motor
# turned by hand, a brick button, a touch sensor and reflected light. 12 seconds are recorded;
# `score` depends on every input and on the random numbers. Made by tools/fish_duel_dx/replay.py,
# used by crates/ev3s/tests/replay_recorder.rs.
var score = 0
var r = 0
var done = 0
#@RPVARS

#@REPLAY
# LEFT and RIGHT held down at the start: this is a replay
wait 0.1
if button.left and button.right:
    rp_mode = 1
if rp_mode == 0:
    wait until button.center
    rp_seed = floor(timer(2) * 997) % 65536
else:
    wait until len(rp_log) > 0
rnd_x = rp_seed
rp_start()
repeat 120:
    tick()
    rp_sample()
    rnd(0, 9)
    score = (score * 3 + rp_x[0] + 2 * rp_x[1] + 5 * rp_v[2] + 7 * rp_v[3] + rp_x[4] + r) % 9973
    if tk_draw == 1:
        screen.clear()
        screen.text(score, 10, 10, font=2)
        screen.rect(20, 60, 10 + abs(rp_x[0]) % 100, 8, fill=True)
        screen.circle(89 + rp_x[1] % 60, 100, 4 + 6 * rp_v[3])
rp_finish(score)
rp_pack()
done = 1
forever:
    wait 1
"""


if __name__ == "__main__":
    import pathlib
    import subprocess

    here = pathlib.Path(__file__).resolve().parent
    root = here.parent.parent
    out = root / "crates" / "ev3s" / "tests" / "data" / "replay_demo.ev3s"
    out.parent.mkdir(exist_ok=True)
    src = DEMO.replace("#@RPVARS", "\n".join(variables(DEMO_CHANNELS)))
    src = src.replace("#@REPLAY", insert((here / "replay.ev3s.in").read_text(encoding="utf-8"), DEMO_CHANNELS, qr=False))
    out.write_text(src, encoding="utf-8")
    for args in (["check", str(out)], ["fmt", "--write", str(out)]):
        r = subprocess.run([str(root / "target" / "debug" / "ev3s")] + args, cwd=root, capture_output=True, text=True)
        print(r.stdout.strip() or r.stderr.strip())
        if r.returncode != 0:
            raise SystemExit(r.returncode)
    print(f"wrote {out.relative_to(root)}")
