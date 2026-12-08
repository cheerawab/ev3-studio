// A full replay: the recorded moves are played again by the program itself, in the simulator
// (crates/ev3-replay as WebAssembly in vm/). The result is a film of LCD pictures and tones.

import { W, H } from './lcd.js';

const FPS = 10;
const STRIDE = 23;
const FRAME = STRIDE * H;
/** seconds of film after the round: "time is up" and the result screen */
const TAIL = 7;
const LED = ['off', 'green', 'red', 'orange'];

/**
 * recording: { program, seed, check, ticks, channels, moves } (pages.js). `base`: URL of this folder.
 * Returns { film } or { error: 'program' | 'run', detail }.
 */
export async function makeFilm(recording, base = new URL('.', import.meta.url)) {
  let meta;
  let rbf;
  try {
    const [m, r] = await Promise.all([fetch(new URL(`programs/${recording.program}.json`, base)), fetch(new URL(`programs/${recording.program}.rbf`, base))]);
    if (!m.ok || !r.ok) return { error: 'program' };
    meta = await m.json();
    rbf = new Uint8Array(await r.arrayBuffer());
  } catch (e) {
    return { error: 'program', detail: String(e) };
  }
  try {
    const vm = await import(new URL('vm/ev3_replay.js', base).href);
    await vm.default();
    return { film: run(vm, rbf, meta, recording) };
  } catch (e) {
    return { error: 'run', detail: String(e) };
  }
}

/** vm: the loaded WebAssembly module (also used by the tests, which load it from disk). */
export function run(vm, rbf, meta, recording) {
  const o = meta.offsets;
  const at = new vm.Offsets(o.rp_log, o.rp_seed, o.rp_mode, o.rp_n, o.rp_check);
  const f = vm.replay(rbf, at, recording.moves, recording.channels, recording.seed, TAIL);
  const film = {
    name: meta.name,
    frames: f.frames(),
    leds: f.leds(),
    tones: f.tones(),
    length: f.len(),
    total: f.len() / FPS,
    roundEnd: f.round_end(),
    // the program came to the same check value as on the brick: the round is the same
    faithful: f.check() === recording.check && f.ticks() === recording.ticks,
  };
  f.free();
  return film;
}

/** Plays a film: the same shape as director.js's Replay (t, done, step, draw, lcd.get, led). */
export class FilmPlayer {
  constructor(film, onTone = () => {}) {
    this.film = film;
    this.onTone = onTone;
    this.t = 0;
    this.tone = 0;
    this.lcd = { get: (x, y) => this.pixel(x, y) };
  }

  get done() {
    return this.t >= this.film.total;
  }

  get frame() {
    return Math.min(this.film.length - 1, Math.max(0, Math.floor(this.t * FPS + 1e-6)));
  }

  get led() {
    const v = this.film.leds[this.frame];
    return v === 0 ? 'off' : LED[((v - 1) % 3) + 1];
  }

  pixel(x, y) {
    if (x < 0 || y < 0 || x >= W || y >= H) return false;
    return ((this.film.frames[this.frame * FRAME + y * STRIDE + (x >> 3)] >> (x & 7)) & 1) === 1;
  }

  step(dt) {
    this.t += dt;
    const tones = this.film.tones;
    while (this.tone * 4 < tones.length && tones[this.tone * 4] <= this.t) {
      const i = this.tone * 4;
      // tones that began long ago (after a jump) are left out
      if (tones[i] > this.t - 0.2) this.onTone(tones[i + 1], tones[i + 2], tones[i + 3]);
      this.tone += 1;
    }
  }

  draw() {}
}
