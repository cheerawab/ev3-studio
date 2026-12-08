// Full replays on the web page (site/replay): the pages of the big QR codes become the recorded
// moves again (pages.js), and the game program plays them in the simulator (film.js with
// crates/ev3-replay as WebAssembly). The round in site/replay/testdata/round.json was played
// and written down by crates/ev3s/tests/fish_duel_dx.rs.
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import * as pagesJs from '../../site/replay/pages.js';
import * as filmJs from '../../site/replay/film.js';

// the page is plain JavaScript (no types)
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const { parseLink, Pages, decodeRecording } = pagesJs as any;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const { run, FilmPlayer } = filmJs as any;

const site = resolve(__dirname, '../../site/replay');
const round = JSON.parse(readFileSync(resolve(site, 'testdata/round.json'), 'utf8'));

class FakeStore {
  items = new Map<string, string>();
  getItem(k: string) {
    return this.items.get(k) ?? null;
  }
  setItem(k: string, v: string) {
    this.items.set(k, v);
  }
  removeItem(k: string) {
    this.items.delete(k);
  }
}

function recording() {
  const pages = new Pages();
  for (const text of round.pages) pages.add(parseLink(text));
  return decodeRecording(pages.words());
}

describe('full replay: pages of the big QR code', () => {
  it('tells the kinds of links apart', () => {
    expect(parseLink('').kind).toBe('none');
    expect(parseLink('#' + '0'.repeat(94)).kind).toBe('events');
    expect(parseLink(round.pages[0]).kind).toBe('page');
    expect(parseLink(round.pages[0].toLowerCase().replace(/^.*#/, '')).kind).toBe('page');
    expect(parseLink(round.pages[0].slice(0, -2)).kind).toBe('bad');
    expect(parseLink('#hello!').kind).toBe('bad');
    // a number above 1023 cannot come from the brick
    expect(parseLink(round.pages[0].slice(0, -2) + 'ZZ').kind).toBe('bad');
  });

  it('collects the pages in any order, also across page loads', () => {
    expect(round.pages.length).toBeGreaterThan(1);
    const store = new FakeStore();
    const a = new Pages(store);
    const order = [...round.pages].reverse();
    expect(a.add(parseLink(order[0]))).toBe('new');
    expect(a.add(parseLink(order[0]))).toBe('again');
    expect(a.complete).toBe(false);
    expect(a.missing).toBe(0);
    // the next scan opens the page anew: what was read is still there
    const b = new Pages(store);
    expect(b.count).toBe(1);
    for (const text of order.slice(1)) expect(b.add(parseLink(text))).toBe('new');
    expect(b.complete).toBe(true);
    expect(b.missing).toBe(-1);
    // a page of another round starts over
    const other = parseLink(round.pages[0]);
    other.session = (other.session + 1) % 1024;
    expect(b.add(other)).toBe('other');
    expect(b.count).toBe(1);
    b.forget();
    expect(new Pages(store).count).toBe(0);
  });

  it('decodes the moves of the round', () => {
    const rec = recording();
    expect(rec.error).toBeUndefined();
    expect([rec.program, rec.seed, rec.check, rec.ticks]).toEqual([round.program, round.seed, round.check, 600]);
    expect(Array.from(rec.moves)).toEqual(round.moves);
    expect([rec.channels, rec.kinds]).toEqual([4, [0, 0, 1, 1]]);
    expect(rec.pages).toBe(round.pages.length);
    // a recording of another program with other inputs (distance, motor, button, touch, light:
    // crates/ev3s/tests/replay_recorder.rs): nothing in the decoder belongs to one game
    const other = JSON.parse(readFileSync(resolve(__dirname, '../../crates/ev3s/tests/data/replay_demo.json'), 'utf8'));
    const o = decodeRecording(other.words);
    expect([o.seed, o.check, o.ticks, o.channels, o.kinds]).toEqual([other.seed, other.check, 120, 5, other.kinds]);
    expect(Array.from(o.moves)).toEqual(other.moves);
    // damaged data is an error, not a crash
    expect(decodeRecording([]).error).toBeDefined();
    expect(decodeRecording(new Array(40).fill(1023)).error).toBeDefined();
  });
});

const wasm = resolve(site, 'vm/ev3_replay_bg.wasm');
const program = resolve(site, `programs/${round.program}.rbf`);

// needs the WebAssembly build (see site/README.md); the program must be the fixture's
describe.skipIf(!existsSync(wasm))('full replay: the program plays the round again', () => {
  it('has the program of the test round', () => {
    expect(existsSync(program), 'run tools/fish_duel_dx/build.py and the Rust test with FISH_DX_FIXTURE=1').toBe(true);
  });

  it('makes the same round, as a film with sound', async () => {
    const path = resolve(site, 'vm/ev3_replay.js');
    const vm = await import(/* @vite-ignore */ path);
    vm.initSync({ module: readFileSync(wasm) });
    const meta = JSON.parse(readFileSync(resolve(site, `programs/${round.program}.json`), 'utf8'));
    const rbf = new Uint8Array(readFileSync(program));
    const rec = recording();
    const film = run(vm, rbf, meta, rec);
    expect(film.faithful).toBe(true);
    expect(film.name).toBe('fish_duel_dx');
    // countdown 2.1 s + round 60 s + 7 s of result screen
    expect(Math.abs(film.total - 69.1)).toBeLessThan(0.5);
    expect(film.frames.length).toBe(film.length * 23 * 128);
    const tones: number[] = [];
    const p = new FilmPlayer(film, (f: number) => tones.push(f));
    let pictures = 0;
    let before = '';
    const leds = new Set<string>();
    while (!p.done) {
      p.step(1 / 30);
      if (p.t > 3 && p.t < 60) {
        // score bar and sea bed are on every picture of the round
        expect(p.lcd.get(60, 0) && p.lcd.get(5, 126)).toBe(true);
        const row = Array.from({ length: 178 }, (_, x) => (p.lcd.get(x, 70) ? '#' : '.')).join('');
        if (row !== before) pictures += 1;
        before = row;
      }
      leds.add(p.led);
    }
    expect(pictures).toBeGreaterThan(100);
    expect(tones.length).toBe(film.tones.length / 4);
    expect(tones.length).toBeGreaterThan(40);
    expect(leds.size).toBeGreaterThan(1);
    // other moves: the program notices that this is not the recorded round
    const other = { ...rec, moves: Float32Array.from(rec.moves) };
    for (let i = 100; i < 160; i++) other.moves[i * 4] = 2;
    expect(run(vm, rbf, meta, other).faithful).toBe(false);
    // two whole rounds in the simulator: slow when the machine is busy
  }, 60000);
});
