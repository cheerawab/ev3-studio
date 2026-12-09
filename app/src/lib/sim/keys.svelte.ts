// Keyboard keys bound to the motors and sensors of the port panel: hold a key to turn a motor by
// hand, to press a touch sensor, or to move a sensor's value. The bindings are the user's (kept
// in localStorage), not the program's. Keys act anywhere in the window except while typing.
import type { Ports, SensorDevice } from '../types';
import type { MotorView } from './controller.svelte';
import { US_MAX_CM, TYPICAL_REFLECTED, type SensorInputs } from './sensors';

/** `KeyboardEvent.code` (the place of the key, whatever the layout) or null = no key. */
export type KeyCode = string | null;

export interface KeyBindings {
  /** false = no key does anything */
  on: boolean;
  /** degrees per second a held motor key turns the shaft */
  motorSpeed: number;
  /** motors A..D: [backward, forward] */
  motors: [KeyCode, KeyCode][];
  /** sensors 1..4: [press / less, more] (a touch sensor is pressed by either) */
  sensors: [KeyCode, KeyCode][];
}

export const MOTOR_SPEEDS = [90, 180, 360, 720, 1440];

export function defaultBindings(): KeyBindings {
  return {
    on: true,
    motorSpeed: 360,
    motors: [
      ['KeyQ', 'KeyW'],
      ['KeyE', 'KeyR'],
      ['KeyT', 'KeyY'],
      ['KeyU', 'KeyI'],
    ],
    sensors: [
      ['Digit1', 'Digit5'],
      ['Digit2', 'Digit6'],
      ['Digit3', 'Digit7'],
      ['Digit4', 'Digit8'],
    ],
  };
}

/** Bindings from saved JSON; anything odd falls back to the default of that place. */
export function normalizeBindings(x: unknown): KeyBindings {
  const d = defaultBindings();
  if (!x || typeof x !== 'object') return d;
  const o = x as Record<string, unknown>;
  if (typeof o.on === 'boolean') d.on = o.on;
  if (typeof o.motorSpeed === 'number' && MOTOR_SPEEDS.includes(o.motorSpeed)) d.motorSpeed = o.motorSpeed;
  const seen = new Set<string>();
  for (const group of ['motors', 'sensors'] as const) {
    const g = o[group];
    if (!Array.isArray(g) || g.length !== 4) continue;
    for (let i = 0; i < 4; i++) {
      const pair = g[i];
      if (!Array.isArray(pair) || pair.length !== 2) continue;
      for (let s = 0; s < 2; s++) {
        const c = pair[s];
        d[group][i][s] = typeof c === 'string' && c.length > 0 && c.length < 24 ? c : c === null ? null : d[group][i][s];
      }
    }
  }
  // one key, one place: a later duplicate loses
  for (const group of [d.motors, d.sensors]) {
    for (const pair of group) {
      for (let s = 0; s < 2; s++) {
        const c = pair[s];
        if (c === null) continue;
        if (seen.has(c)) pair[s] = null;
        else seen.add(c);
      }
    }
  }
  return d;
}

const NAMES: Record<string, string> = {
  Space: 'Space',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  Comma: ',',
  Period: '.',
  Slash: '/',
  Semicolon: ';',
  Quote: "'",
  BracketLeft: '[',
  BracketRight: ']',
  Minus: '-',
  Equal: '=',
  Backquote: '`',
  Backslash: '\\',
  ShiftLeft: 'L Shift',
  ShiftRight: 'R Shift',
};

/** What to print on a key cap for a `KeyboardEvent.code` (US positions). */
export function keyLabel(code: KeyCode): string {
  if (!code) return '';
  if (NAMES[code]) return NAMES[code];
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (/^Numpad/.test(code)) return 'Num ' + code.slice(6);
  return code;
}

export interface Slot {
  kind: 'motor' | 'sensor';
  /** 0..3 */
  index: number;
  slot: 0 | 1;
}

export function findSlot(b: KeyBindings, code: string): Slot | null {
  for (const kind of ['motor', 'sensor'] as const) {
    const g = kind === 'motor' ? b.motors : b.sensors;
    for (let i = 0; i < 4; i++) for (const s of [0, 1] as const) if (g[i][s] === code) return { kind, index: i, slot: s };
  }
  return null;
}

/** Puts `code` (null = none) on a place; the key leaves any other place it was on. */
export function bindKey(b: KeyBindings, at: Slot, code: KeyCode): void {
  if (code !== null) {
    for (const g of [b.motors, b.sensors]) for (const pair of g) for (let s = 0; s < 2; s++) if (pair[s] === code) pair[s] = null;
  }
  (at.kind === 'motor' ? b.motors : b.sensors)[at.index][at.slot] = code;
}

/** The part of the simulator the keys drive (SimController has all of it). */
export interface KeyTarget {
  readonly motors: MotorView[];
  readonly sensors: SensorInputs[];
  grabMotor(i: number): void;
  turnMotor(i: number, deg: number): void;
  releaseMotor(i: number): void;
  setSensorInput(p: number, patch: Partial<SensorInputs>): void;
}

export interface KeyDeps {
  target: KeyTarget;
  ports(): Ports;
  bindings(): KeyBindings;
  requestFrame(cb: (t: number) => void): number;
  cancelFrame(id: number): void;
}

/** what a held sensor key changes per second */
const RATE: Partial<Record<SensorDevice, { field: 'distanceCm' | 'proximity' | 'gyroAngle'; perSec: number; min: number; max: number }>> = {
  ultrasonic: { field: 'distanceCm', perSec: 80, min: 0, max: US_MAX_CM },
  infrared: { field: 'proximity', perSec: 60, min: 0, max: 100 },
  gyro: { field: 'gyroAngle', perSec: 120, min: -Infinity, max: Infinity },
};

const MAX_STEP_S = 0.1;

/** Turns held keys into what a hand would do on the port panel. */
export class KeyDriver {
  #d: KeyDeps;
  /** held keys -> the place each had when it went down (a rebind while held changes nothing) */
  #held = new Map<string, Slot & { dev: string }>();
  #raf = 0;
  #last: number | null = null;
  /** exact value of a sensor while keys move it (the panel shows whole numbers) */
  #exact = new Map<number, number>();

  constructor(d: KeyDeps) {
    this.#d = d;
  }

  /** A key went down. True = the key is bound to a device that is plugged in (it was used). */
  down(code: string): boolean {
    if (this.#held.has(code)) return true;
    const b = this.#d.bindings();
    if (!b.on) return false;
    const at = findSlot(b, code);
    if (!at) return false;
    const ports = this.#d.ports();
    const dev = at.kind === 'motor' ? ports.motors[at.index] : ports.sensors[at.index];
    if (dev === 'none') return false;
    const t = this.#d.target;
    if (at.kind === 'motor') {
      if (!this.#any('motor', at.index)) t.grabMotor(at.index);
    } else if (dev === 'touch') {
      t.setSensorInput(at.index + 1, { touchHeld: true });
    } else if (dev === 'color') {
      // one step per press through the 8 colours
      const id = (t.sensors[at.index].color + (at.slot ? 1 : 7)) % 8;
      t.setSensorInput(at.index + 1, { color: id, reflected: TYPICAL_REFLECTED[id] ?? t.sensors[at.index].reflected });
    } else {
      const r = RATE[dev as SensorDevice];
      if (r && !this.#any('sensor', at.index)) this.#exact.set(at.index, t.sensors[at.index][r.field]);
    }
    this.#held.set(code, { ...at, dev });
    if (!this.#raf) {
      this.#last = null;
      this.#raf = this.#d.requestFrame(this.#frame);
    }
    return true;
  }

  /** A key went up. True = it was one of ours. */
  up(code: string): boolean {
    const h = this.#held.get(code);
    if (!h) return false;
    this.#held.delete(code);
    const t = this.#d.target;
    if (!this.#any(h.kind, h.index)) {
      if (h.kind === 'motor') t.releaseMotor(h.index);
      else if (h.dev === 'touch') t.setSensorInput(h.index + 1, { touchHeld: false });
      else this.#exact.delete(h.index);
    }
    if (this.#held.size === 0 && this.#raf) {
      this.#d.cancelFrame(this.#raf);
      this.#raf = 0;
    }
    return true;
  }

  /** Lets go of everything (the window lost the keyboard: key-up events will not come). */
  releaseAll(): void {
    for (const code of [...this.#held.keys()]) this.up(code);
  }

  get holding(): boolean {
    return this.#held.size > 0;
  }

  #any(kind: Slot['kind'], index: number): boolean {
    for (const h of this.#held.values()) if (h.kind === kind && h.index === index) return true;
    return false;
  }

  #frame = (now: number): void => {
    this.#raf = 0;
    if (this.#held.size === 0) return;
    const dt = this.#last === null ? 0 : Math.min(Math.max(0, (now - this.#last) / 1000), MAX_STEP_S);
    this.#last = now;
    const t = this.#d.target;
    // both keys of a pair held = no movement (the motor is still held in the hand)
    const dir = new Map<string, Slot & { dev: string; sum: number }>();
    for (const h of this.#held.values()) {
      const k = h.kind + h.index;
      const e = dir.get(k) ?? { ...h, sum: 0 };
      e.sum += h.slot ? 1 : -1;
      dir.set(k, e);
    }
    for (const e of dir.values()) {
      if (e.sum === 0 || dt === 0) continue;
      if (e.kind === 'motor') {
        t.turnMotor(e.index, t.motors[e.index].deg + e.sum * this.#d.bindings().motorSpeed * dt);
        continue;
      }
      const r = RATE[e.dev as SensorDevice];
      if (!r) continue;
      const v = Math.min(r.max, Math.max(r.min, (this.#exact.get(e.index) ?? t.sensors[e.index][r.field]) + e.sum * r.perSec * dt));
      this.#exact.set(e.index, v);
      if (Math.round(v) !== t.sensors[e.index][r.field]) t.setSensorInput(e.index + 1, { [r.field]: Math.round(v) });
    }
    this.#raf = this.#d.requestFrame(this.#frame);
  };
}

// ---------------------------------------------------------------------------- the app's keys

const STORE = 'ev3studio.simkeys';

function load(): KeyBindings {
  try {
    return normalizeBindings(JSON.parse(localStorage.getItem(STORE) ?? 'null'));
  } catch {
    return defaultBindings();
  }
}

export const keys = $state({
  bind: load(),
  /** the place waiting for its key (the user clicked its key cap), or null */
  capture: null as Slot | null,
});

export function saveKeys(): void {
  try {
    localStorage.setItem(STORE, JSON.stringify(keys.bind));
  } catch {
    /* ignore */
  }
}

export function resetKeys(): void {
  const on = keys.bind.on;
  keys.bind = defaultBindings();
  keys.bind.on = on;
  keys.capture = null;
  saveKeys();
}

/** True while the keyboard belongs to a text field, the code editor or a dialog. */
export function isTyping(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el || typeof el.closest !== 'function') return false;
  if (el.isContentEditable) return true;
  const tag = el.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
  return !!el.closest('.cm-editor, [contenteditable="true"], [role="dialog"], dialog');
}

const MODIFIERS = new Set(['ShiftLeft', 'ShiftRight', 'ControlLeft', 'ControlRight', 'AltLeft', 'AltRight', 'MetaLeft', 'MetaRight', 'CapsLock']);

/**
 * Listens on the window (capture phase, so a bound key wins over the focused control) and drives
 * `target`. Returns the function that removes the listeners.
 */
export function installSimKeys(target: KeyTarget, ports: () => Ports): () => void {
  const driver = new KeyDriver({
    target,
    ports,
    bindings: () => keys.bind,
    requestFrame: (cb) => requestAnimationFrame(cb),
    cancelFrame: (id) => cancelAnimationFrame(id),
  });
  const down = (e: KeyboardEvent) => {
    if (keys.capture) {
      // the next key is the new binding: Esc = leave it, Backspace / Delete = no key
      if (MODIFIERS.has(e.code) || !e.code) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.code !== 'Escape') {
        bindKey(keys.bind, keys.capture, e.code === 'Backspace' || e.code === 'Delete' ? null : e.code);
        saveKeys();
      }
      keys.capture = null;
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || isTyping(e.target)) return;
    if (document.querySelector('[aria-modal="true"]')) return;
    if (!driver.down(e.code)) return;
    e.preventDefault();
    e.stopPropagation();
  };
  const up = (e: KeyboardEvent) => {
    if (driver.up(e.code)) e.preventDefault();
  };
  const drop = () => driver.releaseAll();
  const hidden = () => {
    if (document.visibilityState === 'hidden') driver.releaseAll();
  };
  window.addEventListener('keydown', down, true);
  window.addEventListener('keyup', up, true);
  window.addEventListener('blur', drop);
  document.addEventListener('visibilitychange', hidden);
  return () => {
    driver.releaseAll();
    window.removeEventListener('keydown', down, true);
    window.removeEventListener('keyup', up, true);
    window.removeEventListener('blur', drop);
    document.removeEventListener('visibilitychange', hidden);
  };
}
