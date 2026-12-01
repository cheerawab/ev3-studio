// Simulator controller (contract: docs/STAGE_B_CONTRACTS.md, "Simulator"). Runs one ev3-vm `Sim`
// in real time with requestAnimationFrame and exposes reactive state for the components.
//
// Real time: every animation frame the virtual target time advances by the wall-clock time since
// the previous frame, clamped to MAX_FRAME_MS (a slow frame or a stalled tab cannot make the
// simulation spiral; it just runs slower than real time for that frame), then `runUntil(target)`.
// While the tab is hidden the loop is paused (no frames, sound silenced, held inputs released).
import { app } from '../state.svelte';
import { core, type Sim, type SimButton, type SimConfig, type SimState } from '../core';
import type { MotorDevice, Ports, SensorDevice } from '../types';
import type { Settings } from '../state.svelte';
import { LCD_H, LCD_W } from './lcd';
import { defaultInputs, sensorValues, type SensorInputs } from './sensors';
import { gyroRateStep } from './angle';
import { createWebSound, type SoundOut } from './sound';

export type SimStatus = 'idle' | 'running' | 'finished' | 'error';
export type { SimButton };

/** Largest virtual-time advance per animation frame (ms). */
export const MAX_FRAME_MS = 100;
/** Statistics window (ms of wall time). */
export const STATS_WINDOW_MS = 1000;

export const BUTTONS: SimButton[] = ['up', 'down', 'left', 'right', 'enter', 'back'];

/** Keyboard shortcut of "reset state": Ctrl+Shift+R (Cmd+Shift+R on macOS). */
export function isResetStateKey(e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>): boolean {
  return (e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && e.key.toLowerCase() === 'r';
}

export interface MotorView {
  /** Absolute shaft angle (degrees, unwrapped). While idle: the dial position set by the user. */
  deg: number;
  /** Rotation count the program reads ("reset rotation" sets it to 0; the shaft does not move). */
  count: number;
  /** Speed °/s. */
  speed: number;
  /** Power the program drives the motor with (-100..100). */
  power: number;
  running: boolean;
  /** Held by the user's hand (dial being dragged). */
  held: boolean;
}

export interface SimStats {
  /** Animation frames per second while running. */
  uiFps: number;
  /** Displayed LCD changes per second (the brick pushes at most 10/s). */
  lcdPushesPerSec: number;
  /** Virtual seconds per wall second (1 = real time). */
  realtimeRatio: number;
  /** VM instructions per wall second. */
  instructionsPerSec: number;
  /** Average / max wall time spent in runUntil per frame (ms). */
  stepMsAvg: number;
  stepMsMax: number;
  /** Frames whose wall-clock step was clamped to MAX_FRAME_MS in the window. */
  clampedFrames: number;
  /** Length of the measured window (ms); 0 = no measurement yet. */
  windowMs: number;
}

export interface SimDeps {
  newSim(rbf: Uint8Array, cfg: SimConfig): Sim;
  requestFrame(cb: (t: number) => void): number;
  cancelFrame(id: number): void;
  now(): number;
  sound: SoundOut;
  ports(): Ports;
  settings(): Settings;
  /** Subscribes to page visibility (hidden = true); returns an unsubscribe function. */
  onVisibility(cb: (hidden: boolean) => void): () => void;
}

function emptyStats(): SimStats {
  return {
    uiFps: 0,
    lcdPushesPerSec: 0,
    realtimeRatio: 0,
    instructionsPerSec: 0,
    stepMsAvg: 0,
    stepMsMax: 0,
    clampedFrames: 0,
    windowMs: 0,
  };
}

function motorType(d: MotorDevice): 'Large' | 'Medium' {
  return d === 'medium' ? 'Medium' : 'Large';
}

type MotorIdx = 0 | 1 | 2 | 3;
type SensorPortNo = 1 | 2 | 3 | 4;

function browserDeps(): SimDeps {
  return {
    newSim: (rbf, cfg) => core.newSim(rbf, cfg),
    requestFrame: (cb) => requestAnimationFrame(cb),
    cancelFrame: (id) => cancelAnimationFrame(id),
    now: () => performance.now(),
    sound: createWebSound(),
    ports: () => app.ports,
    settings: () => app.settings,
    onVisibility: (cb) => {
      if (typeof document === 'undefined') return () => {};
      const f = () => cb(document.visibilityState === 'hidden');
      document.addEventListener('visibilitychange', f);
      return () => document.removeEventListener('visibilitychange', f);
    },
  };
}

export class SimController {
  #status = $state<SimStatus>('idle');
  #time = $state(0);
  #error = $state('');
  #programName = $state('');
  #led = $state(0);
  #lcdVersion = $state(0);
  #paused = $state(false);
  #stats = $state<SimStats>(emptyStats());
  #startedTypes = $state<('Large' | 'Medium')[] | null>(null);

  /** Motor views A..D (reactive; read-only for components – use grab/turn/releaseMotor). */
  readonly motors: MotorView[] = $state(
    [0, 1, 2, 3].map(() => ({ deg: 0, count: 0, speed: 0, power: 0, running: false, held: false })),
  );
  /** Control values of sensor ports 1..4 (index 0..3; reactive; change with setSensorInput). */
  readonly sensors: SensorInputs[] = $state([0, 1, 2, 3].map(() => defaultInputs()));
  /** Brick buttons currently pressed in the UI. */
  readonly pressed: Record<SimButton, boolean> = $state({ up: false, down: false, left: false, right: false, enter: false, back: false });

  #deps: SimDeps;
  #s: Sim | null = null;
  #lcd: Uint8Array = new Uint8Array(LCD_W * LCD_H);
  #raf = 0;
  #lastMs: number | null = null;
  #target = 0;
  #pushes = 0;
  #soundIdx = 0;
  #attached: SensorDevice[] = ['none', 'none', 'none', 'none'];
  #gyroLast = [0, 0, 0, 0];
  #gyroRate = [0, 0, 0, 0];
  #win = { t0: -1, frames: 0, pushes: 0, vt: 0, instr: 0, stepMs: 0, stepMax: 0, clamped: 0 };
  #unsubVis: () => void;

  constructor(deps?: Partial<SimDeps>) {
    this.#deps = { ...browserDeps(), ...deps } as SimDeps;
    this.#unsubVis = this.#deps.onVisibility((hidden) => this.#visibility(hidden));
  }

  // ------------------------------------------------------------------ reactive read-only state
  get status(): SimStatus {
    return this.#status;
  }
  /** Virtual seconds since the program started. */
  get time(): number {
    return this.#time;
  }
  get error(): string {
    return this.#error;
  }
  get programName(): string {
    return this.#programName;
  }
  /** Firmware LED pattern 0..9 (0 while idle). */
  get led(): number {
    return this.#led;
  }
  /** Increments whenever `lcd` changed (redraw trigger). */
  get lcdVersion(): number {
    return this.#lcdVersion;
  }
  /** Displayed LCD, 178*128 bytes, 1 = dark. Not reactive by itself: track `lcdVersion`. */
  get lcd(): Uint8Array {
    return this.#lcd;
  }
  /** Running but paused because the page is hidden. */
  get paused(): boolean {
    return this.#paused;
  }
  get stats(): SimStats {
    return this.#stats;
  }
  get running(): boolean {
    return this.#status === 'running';
  }
  /** True when the motor type of port `i` changed since the running program started. */
  motorTypePending(i: number): boolean {
    const st = this.#startedTypes;
    if (this.#status !== 'running' || !st) return false;
    return motorType(this.#deps.ports().motors[i]) !== st[i];
  }

  // ---------------------------------------------------------------------------- run control
  /** Creates the Sim from app.ports/app.settings and runs it in real time. Call from the user gesture (audio unlock). */
  start(rbf: Uint8Array, programName: string): void {
    this.#teardown();
    const ports = this.#deps.ports();
    const settings = this.#deps.settings();
    if (settings.sound) this.#deps.sound.unlock();
    const motorTypes = ports.motors.map(motorType);
    let s: Sim;
    try {
      s = this.#deps.newSim(rbf, {
        motorTypes,
        programName,
        fontBmps: settings.fontBmps.map((b) => b ?? null),
      });
    } catch (e) {
      this.#programName = programName;
      this.#error = e instanceof Error ? e.message : String(e);
      this.#status = 'error';
      return;
    }
    this.#s = s;
    this.#programName = programName;
    this.#startedTypes = motorTypes;
    this.#error = '';
    this.#time = 0;
    this.#target = 0;
    this.#lastMs = null;
    this.#pushes = s.lcdPushes();
    this.#soundIdx = 0;
    this.#lcd = s.lcd();
    this.#lcdVersion++;
    this.#led = s.led();
    this.#stats = emptyStats();
    this.#resetWindow();
    for (const b of BUTTONS) this.pressed[b] = false;
    for (let i = 0; i < 4; i++) {
      const m = this.motors[i];
      s.setMotorPosition(i as MotorIdx, m.deg);
      if (m.held) s.holdMotor(i as MotorIdx, true);
      m.power = 0;
      m.speed = 0;
      m.running = false;
    }
    for (let p = 1; p <= 4; p++) {
      this.#gyroRate[p - 1] = 0;
      this.#gyroLast[p - 1] = this.sensors[p - 1].gyroAngle;
      this.sensors[p - 1].gyroRate = 0;
      this.#attach(p as SensorPortNo, ports.sensors[p - 1]);
    }
    this.#status = 'running';
    this.#paused = false;
    this.#schedule();
  }

  /** Stops (or leaves the finished/error state): frees the Sim, blank screen, status idle. */
  stop(): void {
    this.#teardown();
    this.#status = 'idle';
    this.#time = 0;
    this.#error = '';
    this.#led = 0;
    this.#lcd = new Uint8Array(LCD_W * LCD_H);
    this.#lcdVersion++;
    this.#startedTypes = null;
    this.#paused = false;
  }

  /** Removes listeners (tests). */
  dispose(): void {
    this.#teardown();
    this.#unsubVis();
  }

  // ---------------------------------------------------------------------------------- inputs
  /** Brick button pressed/released in the UI (pointer or keyboard). */
  pressButton(b: SimButton, down: boolean): void {
    if (down && this.#deps.settings().sound) this.#deps.sound.unlock();
    if (this.pressed[b] === down) return;
    this.pressed[b] = down;
    if (this.#s && this.#status === 'running') this.#s.setButton(b, down);
  }

  releaseButtons(): void {
    for (const b of BUTTONS) if (this.pressed[b]) this.pressButton(b, false);
  }

  /** The user grabs motor `i` (0..3 = A..D): the physics stops moving it. */
  grabMotor(i: number): void {
    const m = this.motors[i];
    if (!m) return;
    m.held = true;
    if (this.#s && this.#status === 'running') this.#s.holdMotor(i as MotorIdx, true);
  }

  /** Turns motor `i` by hand to the absolute angle `deg`. Works while idle too (applied at start). */
  turnMotor(i: number, deg: number): void {
    const m = this.motors[i];
    if (!m || !Number.isFinite(deg)) return;
    const running = !!this.#s && this.#status === 'running';
    // idle: the count follows the dial (a new run starts with counters = shaft position)
    if (!running) m.count = Math.round(deg);
    m.deg = deg;
    if (running) this.#s!.setMotorPosition(i as MotorIdx, deg);
  }

  releaseMotor(i: number): void {
    const m = this.motors[i];
    if (!m) return;
    m.held = false;
    if (this.#s && this.#status === 'running') this.#s.holdMotor(i as MotorIdx, false);
  }

  /** Sets the device on motor port `i` (0..3). Applies at the next start. */
  setMotorDevice(i: number, d: MotorDevice): void {
    const ports = this.#deps.ports();
    if (i >= 0 && i < 4) ports.motors[i] = d;
  }

  /** Sets the device on sensor port `p` (1..4); while running it is attached immediately. */
  setSensorDevice(p: number, d: SensorDevice): void {
    const ports = this.#deps.ports();
    if (p < 1 || p > 4) return;
    ports.sensors[p - 1] = d;
    if (this.#s && this.#status === 'running') this.#attach(p as SensorPortNo, d);
  }

  /** Changes control values of sensor port `p` (1..4); pushed to the running Sim immediately. */
  setSensorInput(p: number, patch: Partial<SensorInputs>): void {
    const s = this.sensors[p - 1];
    if (!s) return;
    Object.assign(s, patch);
    this.#push(p as SensorPortNo);
  }

  // ----------------------------------------------------------------------------- reset state
  /**
   * "Reset state" (重設狀態): the simulated hardware back to its start state – every motor at 0°
   * with counters 0, stopped and let go (dial back to 0), every sensor control at its default
   * (touch released and not latched, colour / reflected / ambient, distance, proximity, gyro angle
   * and rate 0), brick buttons released, status light default.
   *
   * Running: only the hardware is reset; the program keeps running with its clock, variables and
   * screen (like picking the robot up and putting it back). Not running (stopped, finished or
   * failed): additionally the idle screen – LCD cleared, time 0, status "stopped" (= `stop()`).
   */
  resetState(): void {
    for (const b of BUTTONS) this.pressed[b] = false;
    for (let i = 0; i < 4; i++) this.#resetMotorView(i);
    for (let p = 1; p <= 4; p++) this.#resetSensorInputs(p);
    const s = this.#s;
    if (s && this.#status === 'running') {
      s.resetDevices();
      for (let p = 1; p <= 4; p++) this.#push(p as SensorPortNo);
      this.#led = s.led();
    } else {
      this.stop();
    }
  }

  /** Resets motor `i` (0..3 = A..D) only: dial and counters 0, stopped, let go. */
  resetMotor(i: number): void {
    if (!this.motors[i]) return;
    this.#resetMotorView(i);
    if (this.#s && this.#status === 'running') this.#s.resetMotor(i as MotorIdx);
  }

  /** Resets the controls of sensor port `p` (1..4) to their defaults (and that sensor in a running Sim). */
  resetSensor(p: number): void {
    if (!this.sensors[p - 1]) return;
    this.#resetSensorInputs(p);
    if (this.#s && this.#status === 'running') {
      this.#s.resetSensor(p as SensorPortNo);
      this.#push(p as SensorPortNo);
    }
  }

  #resetMotorView(i: number): void {
    Object.assign(this.motors[i], { deg: 0, count: 0, speed: 0, power: 0, running: false, held: false });
  }

  #resetSensorInputs(p: number): void {
    Object.assign(this.sensors[p - 1], defaultInputs());
    this.#gyroLast[p - 1] = 0;
    this.#gyroRate[p - 1] = 0;
  }

  /** Plain snapshot for Playwright / debugging (`window.__ev3sim.snapshot()`). */
  snapshot() {
    return {
      status: this.#status,
      time: this.#time,
      error: this.#error,
      led: this.#led,
      paused: this.#paused,
      lcdVersion: this.#lcdVersion,
      lcdPushes: this.#pushes,
      instructions: this.#s ? this.#s.instructions() : 0,
      stats: { ...this.#stats },
      motors: this.motors.map((m) => ({ ...m })),
      sensors: this.sensors.map((s) => ({ ...s })),
    };
  }

  // -------------------------------------------------------------------------------- internals
  #attach(p: SensorPortNo, kind: SensorDevice): void {
    const s = this.#s;
    if (!s) return;
    s.setSensor(p, kind);
    this.#attached[p - 1] = kind;
    for (const [mode, v] of sensorValues(kind, this.sensors[p - 1])) s.setSensorValue(p, mode, v);
  }

  #push(p: SensorPortNo): void {
    const s = this.#s;
    if (!s || this.#status !== 'running') return;
    const kind = this.#attached[p - 1];
    for (const [mode, v] of sensorValues(kind, this.sensors[p - 1])) s.setSensorValue(p, mode, v);
  }

  #schedule(): void {
    if (this.#raf || this.#paused || this.#status !== 'running') return;
    this.#raf = this.#deps.requestFrame(this.#frame);
  }

  #resetWindow(): void {
    this.#win = { t0: -1, frames: 0, pushes: 0, vt: 0, instr: 0, stepMs: 0, stepMax: 0, clamped: 0 };
  }

  #frame = (nowMs: number): void => {
    this.#raf = 0;
    const s = this.#s;
    if (!s || this.#status !== 'running' || this.#paused) return;
    const dtWall = this.#lastMs === null ? 0 : Math.max(0, nowMs - this.#lastMs);
    this.#lastMs = nowMs;
    const dtMs = Math.min(dtWall, MAX_FRAME_MS);
    this.#target += dtMs / 1000;

    // devices changed by somebody else (e.g. the shell loading a file) while running
    const ports = this.#deps.ports();
    for (let p = 1; p <= 4; p++) {
      if (ports.sensors[p - 1] !== this.#attached[p - 1]) this.#attach(p as SensorPortNo, ports.sensors[p - 1]);
    }
    this.#gyroStep(dtMs / 1000);

    const t0 = this.#deps.now();
    const st: SimState = s.runUntil(this.#target);
    const stepMs = this.#deps.now() - t0;

    this.#time = s.time();
    this.#led = s.led();
    const m = s.motors();
    for (let i = 0; i < 4; i++) {
      const v = this.motors[i];
      const deg = m[i * 6];
      if (v.deg !== deg) v.deg = deg;
      if (v.speed !== m[i * 6 + 1]) v.speed = m[i * 6 + 1];
      if (v.power !== m[i * 6 + 2]) v.power = m[i * 6 + 2];
      if (v.count !== m[i * 6 + 5]) v.count = m[i * 6 + 5];
      const run = m[i * 6 + 3] !== 0;
      if (v.running !== run) v.running = run;
    }
    const pushes = s.lcdPushes();
    if (pushes !== this.#pushes) {
      this.#pushes = pushes;
      this.#lcd = s.lcd();
      this.#lcdVersion++;
    }
    const n = s.soundCount();
    const enabled = this.#deps.settings().sound;
    if (n > this.#soundIdx) {
      const ev = s.soundEvents(this.#soundIdx);
      this.#soundIdx = n;
      this.#deps.sound.handle(ev, enabled);
    } else if (!enabled) {
      this.#deps.sound.handle([], false);
    }

    this.#measure(nowMs, dtWall > MAX_FRAME_MS, stepMs, s);

    if (st !== 'running') {
      this.#finish(st, s);
      return;
    }
    this.#schedule();
  };

  #gyroStep(dt: number): void {
    if (dt <= 0) return;
    for (let i = 0; i < 4; i++) {
      if (this.#attached[i] !== 'gyro') continue;
      const inp = this.sensors[i];
      const delta = inp.gyroAngle - this.#gyroLast[i];
      this.#gyroLast[i] = inp.gyroAngle;
      const r = gyroRateStep(this.#gyroRate[i], delta, dt);
      this.#gyroRate[i] = r;
      const shown = Math.round(r);
      if (shown !== inp.gyroRate) {
        inp.gyroRate = shown;
        this.#s?.setSensorValue((i + 1) as SensorPortNo, 1, shown);
      }
    }
  }

  #measure(nowMs: number, clamped: boolean, stepMs: number, s: Sim): void {
    const w = this.#win;
    if (w.t0 < 0) {
      w.t0 = nowMs;
      w.pushes = this.#pushes;
      w.vt = this.#time;
      w.instr = s.instructions();
      return;
    }
    w.frames++;
    w.stepMs += stepMs;
    w.stepMax = Math.max(w.stepMax, stepMs);
    if (clamped) w.clamped++;
    const el = nowMs - w.t0;
    if (el >= STATS_WINDOW_MS) {
      const instr = s.instructions();
      this.#stats = {
        uiFps: (w.frames * 1000) / el,
        lcdPushesPerSec: ((this.#pushes - w.pushes) * 1000) / el,
        realtimeRatio: ((this.#time - w.vt) * 1000) / el,
        instructionsPerSec: ((instr - w.instr) * 1000) / el,
        stepMsAvg: w.frames ? w.stepMs / w.frames : 0,
        stepMsMax: w.stepMax,
        clampedFrames: w.clamped,
        windowMs: el,
      };
      this.#win = { t0: nowMs, frames: 0, pushes: this.#pushes, vt: this.#time, instr, stepMs: 0, stepMax: 0, clamped: 0 };
    }
  }

  #finish(st: SimState, s: Sim): void {
    this.#error = st === 'error' ? s.error() || 'error' : '';
    this.#status = st === 'error' ? 'error' : 'finished';
    this.#teardown();
  }

  /** Stops the loop and frees the Sim (keeps the last LCD frame and motor positions). */
  #teardown(): void {
    if (this.#raf) this.#deps.cancelFrame(this.#raf);
    this.#raf = 0;
    this.#deps.sound.silence();
    if (this.#s) {
      try {
        this.#s.free();
      } catch {
        /* already freed */
      }
      this.#s = null;
    }
    for (const m of this.motors) {
      m.power = 0;
      m.speed = 0;
      m.running = false;
    }
    for (const b of BUTTONS) this.pressed[b] = false;
    for (const s of this.sensors) s.gyroRate = 0;
    this.#attached = ['none', 'none', 'none', 'none'];
  }

  #visibility(hidden: boolean): void {
    if (hidden) {
      if (this.#status !== 'running') return;
      this.#paused = true;
      if (this.#raf) this.#deps.cancelFrame(this.#raf);
      this.#raf = 0;
      this.#deps.sound.silence();
      // pointer-up events can get lost while hidden: let go of everything held by hand
      this.releaseButtons();
      for (let i = 0; i < 4; i++) if (this.motors[i].held) this.releaseMotor(i);
      for (let p = 1; p <= 4; p++) if (this.sensors[p - 1].touchHeld) this.setSensorInput(p, { touchHeld: false });
    } else if (this.#paused) {
      this.#paused = false;
      this.#lastMs = null;
      this.#resetWindow();
      this.#schedule();
    }
  }
}

/** The app's simulator (singleton). */
export const sim = new SimController();

if (typeof window !== 'undefined') {
  // Playwright / debugging hook: window.__ev3sim.snapshot(), .stats, .lcd
  (window as unknown as { __ev3sim: SimController }).__ev3sim = sim;
}
