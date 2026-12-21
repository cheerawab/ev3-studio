// The melody editor: notes written as text ("C4 D4 E4:2 R G4") -> a user block of `sound.tone` lines.
import { nameIsValid } from './images';

export interface Note {
  /** Hz; 0 is a rest */
  freq: number;
  beats: number;
}

export interface Parsed {
  notes: Note[];
  /** tokens that were not understood */
  bad: string[];
}

const SEMI: Record<string, number> = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };

/** Frequency of a note name like C4, F#3, Bb5 (octave 4 when left out); null when it is not one. */
export function noteFreq(name: string): number | null {
  const m = /^([A-Ga-g])([#b]?)(\d)?$/.exec(name);
  if (!m) return null;
  const semi = SEMI[m[1].toUpperCase()] + (m[2] === '#' ? 1 : m[2] === 'b' ? -1 : 0);
  const oct = m[3] === undefined ? 4 : Number(m[3]);
  const midi = 12 * (oct + 1) + semi;
  return Math.round(440 * 2 ** ((midi - 69) / 12));
}

function beatsOf(s: string): number | null {
  const m = /^(\d+(?:\.\d+)?)(?:\/(\d+))?$/.exec(s);
  if (!m) return null;
  const v = Number(m[1]) / (m[2] ? Number(m[2]) : 1);
  return Number.isFinite(v) && v > 0 && v <= 32 ? v : null;
}

/** `C4 D4:0.5 R:2 E4:1/2` — a note, or R for a rest, then `:` and the beats (1 when left out). */
export function parseMelody(text: string): Parsed {
  const notes: Note[] = [];
  const bad: string[] = [];
  for (const tok of text.split(/[\s,]+/).filter(Boolean)) {
    const [head, len] = tok.split(':');
    const beats = len === undefined ? 1 : beatsOf(len);
    const freq = /^[Rr-]$/.test(head) ? 0 : noteFreq(head);
    if (freq === null || beats === null) bad.push(tok);
    else notes.push({ freq, beats });
  }
  return { notes, bad };
}

const seconds = (beats: number, bpm: number) => Math.round(((beats * 60) / bpm) * 1000) / 1000;

/** The lines of `def name():` that plays the notes. */
export function melodyLines(name: string, notes: Note[], bpm: number, volume: number): string[] {
  const out = [`def ${name}():`];
  if (!notes.length) out.push('    pass');
  for (const n of notes) {
    const s = seconds(n.beats, bpm);
    out.push(n.freq === 0 ? `    wait ${s}` : `    sound.tone(${n.freq}, ${s}${volume === 100 ? '' : `, volume=${volume}`})`);
  }
  return out;
}

export const melodyNameOk = nameIsValid;

/** Plays the notes in the browser (a preview); returns a function that stops it. */
export function playPreview(notes: Note[], bpm: number, volume: number): () => void {
  const AC = window.AudioContext ?? (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
  const ctx = new AC();
  let t = ctx.currentTime + 0.05;
  for (const n of notes) {
    const d = seconds(n.beats, bpm);
    if (n.freq > 0) {
      const o = ctx.createOscillator();
      const g = ctx.createGain();
      o.type = 'square';
      o.frequency.value = n.freq;
      g.gain.setValueAtTime((volume / 100) * 0.15, t);
      g.gain.setValueAtTime(0, t + d * 0.95);
      o.connect(g).connect(ctx.destination);
      o.start(t);
      o.stop(t + d);
    }
    t += d;
  }
  const timer = setTimeout(() => void ctx.close(), (t - ctx.currentTime) * 1000 + 200);
  return () => {
    clearTimeout(timer);
    void ctx.close();
  };
}
