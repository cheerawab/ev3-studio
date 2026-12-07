#!/usr/bin/env python3
"""Makes a video of the bots playing Fish Duel DX in the simulator (needs ffmpeg).

    python3 tools/fish_duel_dx/video.py out.mp4 [--builtin-font]

Runs the bot test with FISH_DX_FRAMES (one PNG per 0.1 s plus the list of tones), turns the tones
into a square-wave sound track like the brick's speaker, and joins both with ffmpeg.
"""
import math
import os
import pathlib
import struct
import subprocess
import sys
import tempfile
import wave

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
RATE = 22050


def sound_track(tones, seconds, path):
    n = int(seconds * RATE)
    buf = [0.0] * n
    for t, freq, ms, vol in tones:
        if freq <= 0:
            continue
        start, length = int(t * RATE), int(ms / 1000 * RATE)
        amp = 0.25 * vol / 100
        for i in range(length):
            j = start + i
            if j >= n:
                break
            # square wave with a short fade in/out (no clicks); a new tone replaces the old one
            env = min(1.0, i / 60, (length - i) / 120)
            buf[j] = amp * env * (1.0 if math.sin(2 * math.pi * freq * i / RATE) >= 0 else -1.0)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(b"".join(struct.pack("<h", int(max(-1, min(1, v)) * 32767)) for v in buf))


def main():
    out = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].startswith("--") else "fish_duel_dx.mp4").resolve()
    env = dict(os.environ)
    if "--builtin-font" in sys.argv:
        env["FISH_DX_FONTS"] = "builtin"
    with tempfile.TemporaryDirectory() as d:
        env["FISH_DX_FRAMES"] = d
        subprocess.run(["cargo", "test", "-q", "-p", "ev3s", "--test", "fish_duel_dx"], cwd=ROOT, env=env, check=True)
        frames = sorted(pathlib.Path(d).glob("f*.png"))
        tones = [tuple(float(v) for v in line.split()) for line in (pathlib.Path(d) / "sound.txt").read_text().splitlines() if line.strip()]
        wav = pathlib.Path(d) / "sound.wav"
        sound_track(tones, len(frames) / 10, wav)
        subprocess.run(
            ["ffmpeg", "-y", "-loglevel", "error", "-framerate", "10", "-i", str(pathlib.Path(d) / "f%05d.png"), "-i", str(wav),
             "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-r", "30", "-c:a", "aac", "-b:a", "96k", "-shortest", str(out)],
            check=True,
        )
    print(f"wrote {out} ({len(frames) / 10:.0f} s, {len(tones)} tones)")


if __name__ == "__main__":
    main()
