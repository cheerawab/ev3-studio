// The replay web page (site/replay): a link from the game's QR code becomes a film in which
// everything the link says happens, at the time it says. The page code is plain JavaScript
// modules without a build step; the link below is the round the bots play in
// crates/ev3s/tests/fish_duel_dx.rs.
import { describe, expect, it } from 'vitest';
import * as page from '../../site/replay/director.js';

// the page is plain JavaScript (no types)
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const { decode, pointsOf, Replay, ROUND, TOTAL } = page as any;

const LINK = '17202D161T343K3X4C5G5U7V7W939DAHALBKCHEEFOGFGUHXIQIRJHLDL7MGNROPQ7Q2RPSSUTVWW1XXXUYCYR00000000';

interface Shown {
  t: number;
  kind: string;
  p?: number;
  pts?: number;
}

function film(link: string) {
  const data = decode(link);
  const sounds: number[] = [];
  const r = new Replay(data, (n: number) => sounds.push(n));
  const shown: Shown[] = [];
  let pop = [0, 0];
  let shark = 0;
  let dark = 0;
  while (!r.done) {
    r.step(1 / 30);
    r.draw();
    const G = r.G;
    if (r.phase === 'round') {
      for (let p = 0; p < 2; p++) {
        if (G.p_pop[p] > pop[p]) shown.push({ t: r.tau, p, kind: G.p_popv[p] > 0 ? 'catch' : G.p_popv[p] === 0 ? 'lost' : 'gulp', pts: G.p_popv[p] });
      }
      if (G.sh_st === 2 && shark !== 2) shown.push({ t: r.tau, kind: 'shark' });
      pop = [...G.p_pop];
      shark = G.sh_st;
      // every picture has the score bar and the sea bed
      if (!r.lcd.get(60, 0) || !r.lcd.get(5, 126)) dark++;
    }
  }
  return { data, r, shown, sounds, dark };
}

describe('Fish Duel DX replay page', () => {
  it('reads the length of the round from the link (a game setting: 60, 90 or 30 s)', () => {
    // third pair: 45 * format + events; format 5 = 30 s
    const short = LINK.slice(0, 4) + '7D' + LINK.slice(6);
    const d = decode(short);
    expect(d.round).toBe(30);
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    expect((page as any).TOTAL).toBeCloseTo(TOTAL - 30, 5);
    expect(d.events.every((e: { t: number }) => e.t < 30)).toBe(true);
    const f = film(short);
    expect(f.r.t).toBeGreaterThanOrEqual(TOTAL - 30);
    expect(f.r.t).toBeLessThan(TOTAL - 25);
    expect(decode(LINK.slice(0, 4) + '4V' + LINK.slice(6)).round).toBe(90);
    expect(decode(LINK.slice(0, 4) + '3M' + LINK.slice(6)).error).toBeDefined();
    expect(decode(LINK).round).toBe(60);
  }, 60000);

  it('reads the link', () => {
    const d = decode('#' + LINK);
    expect(d.scores).toEqual([43, 72]);
    expect(d.events.length).toBe(40);
    expect(d.events.every((e: { t: number }) => e.t >= 0 && e.t < ROUND)).toBe(true);
    expect(decode('').error).toBeDefined();
    expect(decode(LINK.slice(2)).error).toBeDefined();
    expect(decode(LINK.slice(0, 4) + '00' + LINK.slice(6)).error).toBe('format');
  });

  it('shows every event of the link at its time and ends with the same scores', () => {
    const { data, r, shown, sounds, dark } = film(LINK);
    const names = ['catch', 'catch', 'catch', 'catch', 'lost', 'gulp', 'shark'];
    const left = [...shown];
    let worst = 0;
    for (const e of data.events) {
      const kind = names[e.kind];
      const cands = left.filter((s: Shown) => s.kind === kind && (kind === 'shark' || s.p === e.p) && (kind !== 'catch' || s.pts === pointsOf(e)));
      expect(cands.length, `${kind} of P${e.p + 1} at ${e.t.toFixed(1)} s`).toBeGreaterThan(0);
      const best = cands.reduce((a, b) => (Math.abs(a.t - e.t) <= Math.abs(b.t - e.t) ? a : b));
      worst = Math.max(worst, Math.abs(best.t - e.t));
      left.splice(left.indexOf(best), 1);
    }
    expect(left).toEqual([]);
    // one time step of the link is 0.65 s
    expect(worst).toBeLessThan(0.7);
    expect([...r.G.p_sc]).toEqual(data.scores);
    expect(r.G.p_n[0] + r.G.p_n[1]).toBe(data.events.filter((e: { kind: number }) => e.kind <= 3).length);
    expect(dark).toBe(0);
    expect(r.t).toBeGreaterThanOrEqual(TOTAL);
    // jingles: start, strikes, catches, shark, double points, time up, result
    for (const n of [1, 2, 4, 7, 9, 11, 12, 13]) expect(sounds).toContain(n);
  }, 60000);

  it('plays the same film for the same link, and an empty round too', () => {
    const a = film(LINK);
    const b = film(LINK);
    expect(a.shown).toEqual(b.shown);
    expect([...a.r.lcd.bytes]).toEqual([...b.r.lcd.bytes]);
    const empty = film('00001900' + '0'.repeat(86));
    expect(empty.shown).toEqual([]);
    expect([...empty.r.G.p_sc]).toEqual([0, 0]);
    // three whole rounds: slow when the machine is busy
  }, 60000);
});
