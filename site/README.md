# Replay page of Fish Duel DX

Published at <https://cheerawab.github.io/ev3-studio/> by `.github/workflows/pages.yml`. Plain
ES modules, no build step except the simulator.

| | |
|---|---|
| `index.html`, `replay/main.js` | the page: player, sound, video recording, collecting pages |
| `replay/pages.js` | kinds of links; pages of a full replay -> recorded moves (any channels: the recording lists them) |
| `replay/film.js` | full replay: the game program plays the moves again in the simulator |
| `replay/scan.js` | reads further QR code pages with the camera (`vendor/jsQR.js`, Apache 2.0) |
| `replay/director.js`, `lcd.js`, `game.gen.js`, `data.gen.js` | simple replay: acts out the events of the small QR code with the game's own drawing blocks |
| `replay/programs/<number>.rbf` + `.json` | the game programs full replays can be played with (written by `tools/fish_duel_dx/build.py`; a recording names its program by number) |
| `replay/testdata/round.json` | a recorded round: test case and demonstration (written by `FISH_DX_FIXTURE=1 cargo test -p ev3s --test fish_duel_dx`) |
| `replay/vm/` | `crates/ev3-replay` as WebAssembly, not in git |

To try it locally:

    wasm-pack build crates/ev3-replay --release --target web --out-dir ../../site/replay/vm --no-pack
    cd site && python3 -m http.server 5199

Tests: `app/tests/replay-site.test.ts` and `app/tests/replay-full.test.ts` (the second half of
the latter is skipped without `replay/vm/`).
