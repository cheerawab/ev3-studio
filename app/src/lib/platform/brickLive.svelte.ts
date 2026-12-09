// Live view of the connected brick: polls its ports a few times a second and says what the
// numbers mean. Reading only (the firmware's own read commands with "keep type and mode").
import type { MotorDevice, SensorDevice } from '../types';
import type { BrickPorts } from './types';

/** Firmware device types (lms2012.h TYPE_*, sensor type list). */
export const TYPE = { large: 7, medium: 8, newTacho: 9, touch: 16, color: 29, ultrasonic: 30, gyro: 32, infrared: 33, unknown: 125, none: 126, error: 127 } as const;

type Tr = (key: string, args?: Record<string, string | number>) => string;

/** The simulator's name for a motor type, or null when it has none (keep the setting then). */
export function motorDevice(type: number): MotorDevice | null {
  if (type === TYPE.large || type === TYPE.newTacho) return 'large';
  if (type === TYPE.medium) return 'medium';
  if (type === TYPE.none) return 'none';
  return null;
}

/** The simulator's name for a sensor type, or null when it has none. */
export function sensorDevice(type: number): SensorDevice | null {
  switch (type) {
    case TYPE.touch:
      return 'touch';
    case TYPE.color:
      return 'color';
    case TYPE.ultrasonic:
      return 'ultrasonic';
    case TYPE.gyro:
      return 'gyro';
    case TYPE.infrared:
      return 'infrared';
    case TYPE.none:
      return 'none';
    default:
      return null;
  }
}

/** Is something usable plugged in? */
export function present(type: number): boolean {
  return type > 0 && type < 100;
}

/** Name of what is on a port. */
export function deviceName(type: number, tr: Tr): string {
  if (type === TYPE.none) return tr('live.none');
  if (type === TYPE.error) return tr('live.error');
  if (type === TYPE.unknown || type === 124) return tr('live.unknown');
  const m = motorDevice(type);
  if (m) return tr(`sim.dev.${m}`);
  const s = sensorDevice(type);
  if (s) return tr(`sim.dev.${s}`);
  if (type >= 1 && type <= 6) return tr(`live.dev.${type}`);
  return tr('live.type', { n: type });
}

function num(v: number, digits = 0): string {
  if (!Number.isFinite(v)) return '-';
  const r = v.toFixed(digits);
  return digits > 0 ? r.replace(/\.?0+$/, '') : r;
}

/** A sensor reading as [what it measures, the value with its unit]. */
export function sensorText(s: { type: number; mode: number; value: number }, tr: Tr): [string, string] {
  const v = s.value;
  const other: [string, string] = [tr('live.mode', { n: s.mode }), num(v, 1)];
  switch (s.type) {
    case TYPE.touch:
      return s.mode === 0 ? [tr('live.m.touch'), tr(v >= 0.5 ? 'live.pressed' : 'live.released')] : other;
    case TYPE.color:
      if (s.mode === 0) return [tr('live.m.reflect'), `${num(v)}%`];
      if (s.mode === 1) return [tr('live.m.ambient'), `${num(v)}%`];
      if (s.mode === 2) return [tr('live.m.color'), v >= 0 && v <= 7 ? tr(`sim.color.${Math.round(v)}`) : num(v)];
      return other;
    case TYPE.ultrasonic:
      if (s.mode === 0) return [tr('live.m.distance'), `${num(v, 1)} ${tr('sim.unit.cm')}`];
      if (s.mode === 1) return [tr('live.m.distance'), `${num(v, 1)} ${tr('sim.unit.in')}`];
      return other;
    case TYPE.gyro:
      if (s.mode === 0) return [tr('live.m.angle'), `${num(v)}°`];
      if (s.mode === 1) return [tr('live.m.rate'), `${num(v)}${tr('sim.unit.dps')}`];
      return other;
    case TYPE.infrared:
      return s.mode === 0 ? [tr('live.m.proximity'), num(v)] : other;
    default:
      return other;
  }
}

export interface PollDeps {
  /** null = the link is busy, try again; throws = the link is gone or the brick did not answer */
  read(): Promise<BrickPorts | null>;
  /** should it be polling now (connected, switched on, window visible)? */
  wanted(): boolean;
  setTimer(cb: () => void, ms: number): unknown;
  clearTimer(id: unknown): void;
  onData(d: BrickPorts): void;
  onError(message: string): void;
}

export const POLL_MS = 300;
/** after a failed read (the brick may be busy starting a program) */
export const RETRY_MS = 1500;

/** One read at a time, the next one a little after the answer came. */
export class LivePoller {
  #d: PollDeps;
  #timer: unknown = null;
  #reading = false;

  constructor(d: PollDeps) {
    this.#d = d;
  }

  /** Call when anything `wanted()` depends on changed. */
  kick(): void {
    if (this.#reading || this.#timer !== null || !this.#d.wanted()) return;
    void this.#once();
  }

  stop(): void {
    if (this.#timer !== null) this.#d.clearTimer(this.#timer);
    this.#timer = null;
  }

  async #once(): Promise<void> {
    this.#reading = true;
    let wait = POLL_MS;
    try {
      const d = await this.#d.read();
      if (d) this.#d.onData(d);
    } catch (e) {
      this.#d.onError(e instanceof Error ? e.message : String(e));
      wait = RETRY_MS;
    }
    this.#reading = false;
    if (!this.#d.wanted()) return;
    this.#timer = this.#d.setTimer(() => {
      this.#timer = null;
      this.kick();
    }, wait);
  }
}

function loadOn(): boolean {
  try {
    return localStorage.getItem('ev3studio.bricklive') !== '0';
  } catch {
    return true;
  }
}

export const live = $state({
  /** the user's switch */
  on: loadOn(),
  data: null as BrickPorts | null,
  error: '',
});

export function setLiveOn(on: boolean): void {
  live.on = on;
  try {
    localStorage.setItem('ev3studio.bricklive', on ? '1' : '0');
  } catch {
    /* ignore */
  }
}
