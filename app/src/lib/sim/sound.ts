// Simulator sound: plays the VM's sound log (tones) with WebAudio.
// SoundScheduler holds the logic (testable with a fake sink); WebAudioSink is the browser output.
import type { SoundEvent } from '../core';

/** Where tones go. Times are in the sink's clock (seconds, like AudioContext.currentTime). */
export interface ToneSink {
  readonly time: number;
  /** Starts a tone at `at`; returns an id. */
  startTone(frequency: number, gain: number, at: number): number;
  /** Stops tone `id` at `at` (short release, no click). */
  stopTone(id: number, at: number): void;
}

/** Output used by the controller (SoundScheduler implements it). */
export interface SoundOut {
  /** Create/resume the audio output; call from a user gesture. */
  unlock(): void;
  /** New VM sound events (may be empty); `enabled` = app.settings.sound. */
  handle(events: SoundEvent[], enabled: boolean): void;
  /** Stop whatever is playing. */
  silence(): void;
}

/** Scheduling latency so the events of one frame keep their spacing. */
export const SOUND_LATENCY = 0.008;
/** Gain at volume 100 (the oscillator is square-ish, so keep it moderate). */
export const MAX_GAIN = 0.15;
/** Sound files are not available in the simulator; a short blip marks them. */
export const FILE_BLIP_HZ = 880;
export const FILE_BLIP_S = 0.12;

export function volumeGain(volume: number): number {
  const v = Number.isFinite(volume) ? Math.max(0, Math.min(100, volume)) : 0;
  return (MAX_GAIN * v) / 100;
}

export class SoundScheduler implements SoundOut {
  /** The tone that is playing (or scheduled): id and stop time (null = until BREAK). */
  private cur: { id: number; until: number | null } | null = null;

  constructor(
    private sink: () => ToneSink | null,
    private unlockFn: () => void = () => {},
  ) {}

  unlock(): void {
    this.unlockFn();
  }

  get playing(): boolean {
    const s = this.sink();
    if (!this.cur || !s) return false;
    return this.cur.until === null || this.cur.until > s.time;
  }

  handle(events: SoundEvent[], enabled: boolean): void {
    if (!enabled) {
      this.silence();
      return;
    }
    if (events.length === 0) return;
    const sink = this.sink();
    if (!sink) return;
    const base = sink.time + SOUND_LATENCY;
    const t0 = events[0].time;
    for (const e of events) {
      const at = base + Math.max(0, e.time - t0);
      switch (e.kind) {
        case 'Tone':
          this.stopAt(sink, at);
          if (e.frequency > 0 && e.volume > 0) {
            const id = sink.startTone(e.frequency, volumeGain(e.volume), at);
            const until = e.duration_ms > 0 ? at + e.duration_ms / 1000 : null;
            if (until !== null) sink.stopTone(id, until);
            this.cur = { id, until };
          }
          break;
        case 'Break':
          this.stopAt(sink, at);
          break;
        case 'File':
        case 'RepeatFile': {
          this.stopAt(sink, at);
          if (e.volume > 0) {
            const id = sink.startTone(FILE_BLIP_HZ, volumeGain(e.volume) * 0.6, at);
            sink.stopTone(id, at + FILE_BLIP_S);
            this.cur = { id, until: at + FILE_BLIP_S };
          }
          break;
        }
      }
    }
  }

  silence(): void {
    const sink = this.sink();
    if (sink) this.stopAt(sink, sink.time);
    else this.cur = null;
  }

  /** Stops the current tone at `at` unless it already ends earlier. */
  private stopAt(sink: ToneSink, at: number): void {
    const c = this.cur;
    this.cur = null;
    if (!c) return;
    if (c.until === null || at < c.until) sink.stopTone(c.id, at);
  }
}

/** WebAudio output: square-ish oscillator (odd harmonics) through a gain envelope. */
export class WebAudioSink implements ToneSink {
  private ctx: AudioContext | null = null;
  private wave: PeriodicWave | null = null;
  private nodes = new Map<number, { osc: OscillatorNode; gain: GainNode; level: number }>();
  private next = 1;

  /** Creates/resumes the AudioContext (call from a user gesture). */
  unlock(): void {
    try {
      if (!this.ctx) {
        const Ctor = globalThis.AudioContext ?? (globalThis as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
        if (!Ctor) return;
        this.ctx = new Ctor();
      }
      if (this.ctx.state === 'suspended') void this.ctx.resume();
    } catch {
      this.ctx = null;
    }
  }

  get ready(): boolean {
    return this.ctx !== null && this.ctx.state === 'running';
  }

  get time(): number {
    return this.ctx?.currentTime ?? 0;
  }

  private periodicWave(ctx: AudioContext): PeriodicWave {
    if (!this.wave) {
      // band-limited square: odd harmonics 1/n up to the 9th (softer than OscillatorType 'square')
      const n = 10;
      const real = new Float32Array(n);
      const imag = new Float32Array(n);
      for (let h = 1; h < n; h += 2) imag[h] = 1 / h;
      this.wave = ctx.createPeriodicWave(real, imag);
    }
    return this.wave;
  }

  startTone(frequency: number, gain: number, at: number): number {
    const ctx = this.ctx;
    const id = this.next++;
    if (!ctx) return id;
    const osc = ctx.createOscillator();
    osc.setPeriodicWave(this.periodicWave(ctx));
    osc.frequency.value = Math.max(20, Math.min(20000, frequency));
    const g = ctx.createGain();
    const t = Math.max(at, ctx.currentTime);
    g.gain.setValueAtTime(0, t);
    g.gain.linearRampToValueAtTime(gain, t + 0.004);
    osc.connect(g).connect(ctx.destination);
    osc.start(t);
    osc.onended = () => {
      this.nodes.delete(id);
      g.disconnect();
    };
    this.nodes.set(id, { osc, gain: g, level: gain });
    return id;
  }

  stopTone(id: number, at: number): void {
    const n = this.nodes.get(id);
    const ctx = this.ctx;
    if (!n || !ctx) return;
    const t = Math.max(at, ctx.currentTime);
    try {
      n.gain.gain.cancelScheduledValues(t);
      n.gain.gain.setValueAtTime(n.level, t);
      n.gain.gain.linearRampToValueAtTime(0, t + 0.008);
      n.osc.stop(t + 0.02);
    } catch {
      /* already stopped */
    }
  }
}

/** The app's sound output (one AudioContext, created on the first user gesture). */
export function createWebSound(): SoundOut {
  const sink = new WebAudioSink();
  return new SoundScheduler(
    () => (sink.ready ? sink : null),
    () => sink.unlock(),
  );
}
