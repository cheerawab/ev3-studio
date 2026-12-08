// Links from the brick's QR codes.
//
// Small code (94 characters after the #): scores and events of a round, see director.js.
// Big code (334 characters): one page of a full replay, the recorded moves of a round. The
// characters are 167 numbers (two base-36 digits each):
//   number 0     seed % 1024 (the same on all pages of one recording)
//   number 1     page * 32 + pages - 1
//   number 2...  165 numbers of 10 bits: the recording, see tools/fish_duel_dx/replay.ev3s.in
// The recording says itself how many channels (inputs) it has and of which kind, so nothing
// here depends on the program that made it.

const DIGITS = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ';
export const PAGE_CHARS = 334;
export const EVENT_CHARS = 94;
const PER_PAGE = 165;

/** The part after the # of a link (or the whole link) -> what kind of link it is. */
export function parseLink(text) {
  const frag = String(text || '').replace(/^.*#/, '').trim().toUpperCase();
  if (!frag) return { kind: 'none' };
  if (![...frag].every((c) => DIGITS.includes(c))) return { kind: 'bad' };
  if (frag.length === EVENT_CHARS) return { kind: 'events', text: frag };
  if (frag.length !== PAGE_CHARS) return { kind: 'bad' };
  const nums = [];
  for (let i = 0; i < frag.length; i += 2) nums.push(DIGITS.indexOf(frag[i]) * 36 + DIGITS.indexOf(frag[i + 1]));
  const [session, where] = nums;
  const page = Math.floor(where / 32);
  const pages = (where % 32) + 1;
  if (session > 1023 || where > 1023 || page >= pages || nums.some((n) => n > 1023)) return { kind: 'bad' };
  return { kind: 'page', text: frag, session, page, pages, words: nums.slice(2) };
}

/** Collects the pages of one recording. `store`: something like localStorage (optional). */
export class Pages {
  constructor(store = null) {
    this.store = store;
    this.session = -1;
    this.pages = 0;
    this.got = [];
    try {
      const saved = JSON.parse((store && store.getItem('fishdx-pages')) || 'null');
      // pages scanned in the last half hour belong to the round just played
      if (saved && Date.now() - saved.at < 30 * 60 * 1000) for (const t of saved.texts) this.add(parseLink(t), false);
    } catch {
      /* nothing saved */
    }
  }

  /** Returns 'new', 'again' or 'other' (a page of another recording: starts over with it). */
  add(link, save = true) {
    if (link.kind !== 'page') return 'bad';
    let result = 'new';
    if (link.session !== this.session || link.pages !== this.pages) {
      result = this.session < 0 ? 'new' : 'other';
      this.session = link.session;
      this.pages = link.pages;
      this.got = [];
    }
    if (this.got[link.page]) return result === 'other' ? 'other' : 'again';
    this.got[link.page] = link;
    if (save && this.store) {
      try {
        this.store.setItem('fishdx-pages', JSON.stringify({ at: Date.now(), texts: this.got.filter(Boolean).map((p) => p.text) }));
      } catch {
        /* private mode */
      }
    }
    return result;
  }

  get count() {
    return this.got.filter(Boolean).length;
  }

  get complete() {
    return this.pages > 0 && this.count === this.pages;
  }

  /** Lowest page still missing (0-based), -1 when complete. */
  get missing() {
    for (let i = 0; i < this.pages; i++) if (!this.got[i]) return i;
    return -1;
  }

  words() {
    return this.got.flatMap((p) => p.words);
  }

  forget() {
    this.session = -1;
    this.pages = 0;
    this.got = [];
    try {
      if (this.store) this.store.removeItem('fishdx-pages');
    } catch {
      /* private mode */
    }
  }
}

class Bits {
  constructor(words) {
    this.words = words;
    this.pos = 0;
  }
  bit() {
    const w = this.words[Math.floor(this.pos / 10)] || 0;
    const b = (w >> (9 - (this.pos % 10))) & 1;
    this.pos += 1;
    return b;
  }
  bits(n) {
    let v = 0;
    for (let i = 0; i < n; i++) v = v * 2 + this.bit();
    return v;
  }
  /** Exp-Golomb code of order k */
  eg(k) {
    let zeros = 0;
    while (this.bit() === 0) {
      zeros += 1;
      if (zeros > 24) throw new Error('broken recording');
    }
    const q = 2 ** zeros + this.bits(zeros);
    return (q - 1) * 2 ** k + this.bits(k);
  }
}

/** A channel that counts steps (a reel, a sensor reading): steps per tick. */
function steps(b, ticks) {
  const out = [];
  let prev = 0;
  let a = 4;
  let n = 1;
  while (out.length < ticks) {
    if (prev === 0) {
      let rest = b.eg(2);
      while (rest-- > 0 && out.length < ticks) out.push(0);
      if (out.length === ticks) break;
      const e = b.eg(0);
      prev = e % 2 === 0 ? e / 2 + 1 : -(e + 1) / 2;
    } else {
      let k = 0;
      while (n * 2 ** k < a) k += 1;
      let q = 0;
      while (q < 12 && b.bit() === 1) q += 1;
      const e = q < 12 ? q * 2 ** k + b.bits(k) : b.bits(8);
      prev += e % 2 === 1 ? (e + 1) / 2 : -e / 2;
      a += e;
      n += 1;
      if (n >= 16) {
        a = Math.floor(a / 2);
        n = 8;
      }
    }
    out.push(prev);
  }
  return out;
}

/** A switch (touch sensor, button): 0 / 1 per tick. */
function switches(b, ticks) {
  const out = [];
  let state = 0;
  while (out.length < ticks) {
    let same = b.eg(2);
    while (same-- > 0 && out.length < ticks) out.push(state);
    if (out.length < ticks) {
      state = 1 - state;
      out.push(state);
    }
  }
  return out;
}

/**
 * The numbers of all pages -> { program, seed, ticks, check, channels, kinds, moves } or
 * { error }. moves: `channels` numbers per tick.
 */
export function decodeRecording(words) {
  try {
    const h = new Bits(words);
    const format = h.bits(4);
    if (format !== 2) return { error: 'format' };
    const program = h.bits(16);
    const seed = h.bits(16);
    const ticks = h.bits(12);
    const check = h.bits(10);
    const channels = h.bits(4);
    const kinds = [];
    const lens = [];
    for (let c = 0; c < channels; c++) {
      kinds.push(h.bits(2));
      lens.push(h.bits(10));
    }
    let start = Math.ceil(h.pos / 10);
    if (start + lens.reduce((x, y) => x + y, 0) > words.length || ticks === 0 || channels === 0 || kinds.some((k) => k > 1)) return { error: 'length' };
    const cols = lens.map((len, c) => {
      const b = new Bits(words.slice(start, start + len));
      start += len;
      const col = kinds[c] === 0 ? steps(b, ticks) : switches(b, ticks);
      if (b.pos > len * 10) throw new Error('broken recording');
      return col;
    });
    const moves = new Float32Array(ticks * channels);
    for (let i = 0; i < ticks; i++) for (let c = 0; c < channels; c++) moves[i * channels + c] = cols[c][i];
    return { program, seed, ticks, check, channels, kinds, moves, numbers: start, pages: Math.ceil(start / PER_PAGE) };
  } catch (e) {
    return { error: String(e.message || e) };
  }
}
