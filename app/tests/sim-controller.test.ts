import { describe, expect, it } from 'vitest';
import type { Sim, SimButton, SimConfig, SimState, SoundEvent } from '../src/lib/core';
import type { Ports, SensorDevice } from '../src/lib/types';
import type { Settings } from '../src/lib/state.svelte';
import { MAX_FRAME_MS, SimController } from '../src/lib/sim/controller.svelte';
import type { SoundOut } from '../src/lib/sim/sound';
import { LCD_H, LCD_W } from '../src/lib/sim/lcd';

type Call = [string, ...unknown[]];

class FakeSim implements Sim {
  t = 0;
  calls: Call[] = [];
  pushes = 0;
  screen = new Uint8Array(LCD_W * LCD_H);
  m = new Float64Array(20);
  ledV = 7;
  sounds: SoundEvent[] = [];
  instr = 0;
  /** returns this state once t reaches `endAt` */
  endAt = Infinity;
  endState: SimState = 'finished';
  freed = false;
  cfg: SimConfig;
  constructor(cfg: SimConfig) {
    this.cfg = cfg;
  }
  runUntil(t: number): SimState {
    this.calls.push(['runUntil', t]);
    if (t >= this.endAt) {
      this.t = this.endAt;
      return this.endState;
    }
    this.instr += Math.max(0, t - this.t) * 1e5;
    this.t = t;
    return 'running';
  }
  error(): string {
    return this.endState === 'error' ? 'ARRAY_READ out of range' : '';
  }
  time(): number {
    return this.t;
  }
  instructions(): number {
    return this.instr;
  }
  lcd(): Uint8Array {
    return this.screen.slice();
  }
  lcdPushes(): number {
    return this.pushes;
  }
  setButton(b: SimButton, pressed: boolean): void {
    this.calls.push(['setButton', b, pressed]);
  }
  setSensor(port: 1 | 2 | 3 | 4, kind: SensorDevice): void {
    this.calls.push(['setSensor', port, kind]);
  }
  setSensorValue(port: 1 | 2 | 3 | 4, mode: number, value: number): void {
    this.calls.push(['setSensorValue', port, mode, value]);
  }
  setTouch(port: 1 | 2 | 3 | 4, pressed: boolean): void {
    this.calls.push(['setTouch', port, pressed]);
  }
  setMotorPosition(port: 0 | 1 | 2 | 3, degrees: number): void {
    this.calls.push(['setMotorPosition', port, degrees]);
    this.m[port * 5] = degrees;
  }
  holdMotor(port: 0 | 1 | 2 | 3, held: boolean): void {
    this.calls.push(['holdMotor', port, held]);
  }
  motors(): Float64Array {
    return this.m.slice();
  }
  led(): number {
    return this.ledV;
  }
  soundCount(): number {
    return this.sounds.length;
  }
  soundEvents(from: number): SoundEvent[] {
    return this.sounds.slice(from);
  }
  free(): void {
    this.freed = true;
  }
  of(name: string): Call[] {
    return this.calls.filter((c) => c[0] === name);
  }
}

function setup(opts: { throwOnNew?: boolean } = {}) {
  const ports: Ports = { motors: ['none', 'large', 'medium', 'none'], sensors: ['touch', 'color', 'none', 'gyro'] };
  const settings: Settings = { fontBmps: [null, null, null, null], lcdScale: 0, sound: true, editorFontSize: 15 };
  const sims: FakeSim[] = [];
  let pending: ((t: number) => void) | null = null;
  let rafId = 0;
  let wall = 1000;
  const sound = { unlocks: 0, batches: [] as [SoundEvent[], boolean][], silences: 0 };
  const out: SoundOut = {
    unlock: () => sound.unlocks++,
    handle: (ev, en) => sound.batches.push([ev, en]),
    silence: () => sound.silences++,
  };
  let visCb: (hidden: boolean) => void = () => {};
  const c = new SimController({
    newSim: (_rbf, cfg) => {
      if (opts.throwOnNew) throw new Error('bad image');
      const s = new FakeSim(cfg);
      sims.push(s);
      return s;
    },
    requestFrame: (cb) => {
      pending = cb;
      return ++rafId;
    },
    cancelFrame: () => {
      pending = null;
    },
    now: () => wall,
    sound: out,
    ports: () => ports,
    settings: () => settings,
    onVisibility: (cb) => {
      visCb = cb;
      return () => {};
    },
  });
  /** advance the wall clock by `ms` and run the pending animation frame (if any) */
  const frame = (ms: number): boolean => {
    wall += ms;
    const f = pending;
    pending = null;
    if (!f) return false;
    f(wall);
    return true;
  };
  return {
    c,
    ports,
    settings,
    sims,
    sound,
    frame,
    hasFrame: () => pending !== null,
    setHidden: (h: boolean) => visCb(h),
    sim: () => sims[sims.length - 1],
  };
}

const rbf = new Uint8Array([1, 2, 3]);

describe('sim controller', () => {
  it('starts a Sim from the ports and settings', () => {
    const t = setup();
    t.c.turnMotor(1, 90); // dial turned while idle
    t.c.setSensorInput(1, { touchLatched: true });
    t.c.setSensorInput(2, { color: 4, reflected: 61 });
    t.c.start(rbf, 'prog');
    const s = t.sim();
    expect(s.cfg.motorTypes).toEqual(['Large', 'Large', 'Medium', 'Large']);
    expect(s.cfg.programName).toBe('prog');
    expect(s.cfg.fontBmps).toEqual([null, null, null, null]);
    expect(t.c.status).toBe('running');
    expect(t.c.programName).toBe('prog');
    expect(s.of('setMotorPosition')).toEqual([
      ['setMotorPosition', 0, 0],
      ['setMotorPosition', 1, 90],
      ['setMotorPosition', 2, 0],
      ['setMotorPosition', 3, 0],
    ]);
    expect(s.of('setSensor')).toEqual([
      ['setSensor', 1, 'touch'],
      ['setSensor', 2, 'color'],
      ['setSensor', 3, 'none'],
      ['setSensor', 4, 'gyro'],
    ]);
    expect(s.of('setSensorValue')).toContainEqual(['setSensorValue', 1, 0, 1]);
    expect(s.of('setSensorValue')).toContainEqual(['setSensorValue', 2, 0, 61]);
    expect(s.of('setSensorValue')).toContainEqual(['setSensorValue', 2, 2, 4]);
    expect(t.sound.unlocks).toBe(1);
    expect(t.hasFrame()).toBe(true);
    t.c.dispose();
  });

  it('follows the wall clock and clamps long frames', () => {
    const t = setup();
    t.c.start(rbf, 'p');
    const s = t.sim();
    t.frame(16); // first frame: no advance
    expect(s.of('runUntil')[0][1]).toBe(0);
    for (let i = 0; i < 10; i++) t.frame(20);
    expect(t.c.time).toBeCloseTo(0.2);
    t.frame(5000); // stalled tab / slow frame
    expect(t.c.time).toBeCloseTo(0.2 + MAX_FRAME_MS / 1000);
    t.frame(16);
    expect(t.c.time).toBeCloseTo(0.316);
    t.c.dispose();
  });

  it('redraws the LCD only when the displayed picture changed', () => {
    const t = setup();
    t.c.start(rbf, 'p');
    const s = t.sim();
    const v0 = t.c.lcdVersion;
    for (let i = 0; i < 5; i++) t.frame(16);
    expect(t.c.lcdVersion).toBe(v0);
    s.screen[5] = 1;
    s.pushes++;
    t.frame(16);
    expect(t.c.lcdVersion).toBe(v0 + 1);
    expect(t.c.lcd[5]).toBe(1);
    t.frame(16);
    expect(t.c.lcdVersion).toBe(v0 + 1);
    t.c.dispose();
  });

  it('publishes motor state, LED and sounds each frame', () => {
    const t = setup();
    t.c.start(rbf, 'p');
    const s = t.sim();
    s.m.set([123, 500, 50, 1, 1], 5); // motor B
    s.ledV = 4;
    s.sounds.push({ time: 0, kind: 'Tone', frequency: 440, duration_ms: 100, volume: 50 });
    t.frame(16);
    expect(t.c.motors[1]).toMatchObject({ deg: 123, speed: 500, power: 50, running: true });
    expect(t.c.led).toBe(4);
    expect(t.sound.batches.at(-1)?.[0]).toHaveLength(1);
    t.frame(16); // no new events -> nothing
    expect(t.sound.batches).toHaveLength(1);
    t.settings.sound = false;
    t.frame(16); // switched off -> silence request
    expect(t.sound.batches.at(-1)).toEqual([[], false]);
    t.c.dispose();
  });

  it('keeps the last picture when the program finishes', () => {
    const t = setup();
    t.c.start(rbf, 'p');
    const s = t.sim();
    s.endAt = 0.05;
    s.screen.fill(1);
    s.pushes++;
    s.ledV = 1;
    s.m.set([10, 0, 40, 1, 0], 0);
    t.frame(16);
    for (let i = 0; i < 5 && t.hasFrame(); i++) t.frame(16);
    expect(t.c.status).toBe('finished');
    expect(t.c.error).toBe('');
    expect(s.freed).toBe(true);
    expect(t.hasFrame()).toBe(false);
    expect(t.c.lcd.every((b) => b === 1)).toBe(true);
    expect(t.c.led).toBe(1);
    expect(t.c.motors[0]).toMatchObject({ deg: 10, power: 0, running: false });
    expect(t.sound.silences).toBeGreaterThan(0);
    t.c.dispose();
  });

  it('reports errors', () => {
    const t = setup();
    t.c.start(rbf, 'p');
    const s = t.sim();
    s.endAt = 0.01;
    s.endState = 'error';
    t.frame(16);
    t.frame(16);
    expect(t.c.status).toBe('error');
    expect(t.c.error).toBe('ARRAY_READ out of range');
    expect(s.freed).toBe(true);
    t.c.dispose();

    const u = setup({ throwOnNew: true });
    u.c.start(rbf, 'x');
    expect(u.c.status).toBe('error');
    expect(u.c.error).toBe('bad image');
    expect(u.hasFrame()).toBe(false);
    u.c.dispose();
  });

  it('stop frees the Sim and clears the screen; restart frees the old Sim', () => {
    const t = setup();
    t.c.start(rbf, 'p');
    const a = t.sim();
    a.screen.fill(1);
    a.pushes++;
    t.frame(16);
    t.c.start(rbf, 'p2');
    expect(a.freed).toBe(true);
    expect(t.sims).toHaveLength(2);
    t.frame(16);
    t.c.stop();
    expect(t.sim().freed).toBe(true);
    expect(t.c.status).toBe('idle');
    expect(t.c.time).toBe(0);
    expect(t.c.led).toBe(0);
    expect(t.c.lcd.some((b) => b !== 0)).toBe(false);
    expect(t.hasFrame()).toBe(false);
    t.c.dispose();
  });

  it('pauses while the page is hidden and resumes without a time jump', () => {
    const t = setup();
    t.c.start(rbf, 'p');
    t.frame(16);
    t.frame(16);
    t.c.pressButton('enter', true);
    t.setHidden(true);
    expect(t.c.paused).toBe(true);
    expect(t.hasFrame()).toBe(false);
    expect(t.c.pressed.enter).toBe(false);
    expect(t.sim().of('setButton')).toEqual([
      ['setButton', 'enter', true],
      ['setButton', 'enter', false],
    ]);
    const before = t.c.time;
    t.setHidden(false);
    expect(t.c.paused).toBe(false);
    t.frame(60_000); // first frame after resume: no advance
    expect(t.c.time).toBeCloseTo(before);
    t.frame(16);
    expect(t.c.time).toBeCloseTo(before + 0.016);
    t.c.dispose();
  });

  it('forwards buttons, hand-turned motors and sensor changes', () => {
    const t = setup();
    t.c.start(rbf, 'p');
    const s = t.sim();
    t.c.pressButton('left', true);
    t.c.pressButton('left', true); // no duplicate
    t.c.pressButton('left', false);
    expect(s.of('setButton')).toEqual([
      ['setButton', 'left', true],
      ['setButton', 'left', false],
    ]);
    t.c.grabMotor(1);
    t.c.turnMotor(1, 270);
    t.frame(16);
    expect(t.c.motors[1].deg).toBe(270);
    expect(t.c.motors[1].held).toBe(true);
    t.c.releaseMotor(1);
    expect(s.of('holdMotor')).toEqual([
      ['holdMotor', 1, true],
      ['holdMotor', 1, false],
    ]);
    s.calls.length = 0;
    t.c.setSensorInput(1, { touchHeld: true });
    expect(s.calls).toEqual([['setSensorValue', 1, 0, 1]]);
    s.calls.length = 0;
    t.c.setSensorDevice(3, 'ultrasonic');
    expect(t.ports.sensors[2]).toBe('ultrasonic');
    expect(s.calls[0]).toEqual(['setSensor', 3, 'ultrasonic']);
    expect(s.calls).toContainEqual(['setSensorValue', 3, 0, 50]);
    // a change made elsewhere (e.g. the shell) is picked up on the next frame
    s.calls.length = 0;
    t.ports.sensors[0] = 'infrared';
    t.frame(16);
    expect(s.calls).toContainEqual(['setSensor', 1, 'infrared']);
    // motor type changes only apply at the next start
    expect(t.c.motorTypePending(2)).toBe(false);
    t.c.setMotorDevice(2, 'large');
    expect(t.c.motorTypePending(2)).toBe(true);
    t.c.dispose();
  });

  it('computes the gyro rate from the dial speed', () => {
    const t = setup();
    t.c.start(rbf, 'p');
    const s = t.sim();
    t.frame(16);
    let a = 0;
    for (let i = 0; i < 30; i++) {
      a += 3; // 3° per 20 ms = 150 °/s
      t.c.setSensorInput(4, { gyroAngle: a });
      t.frame(20);
    }
    expect(t.c.sensors[3].gyroRate).toBeGreaterThan(140);
    const rates = s.of('setSensorValue').filter((c) => c[1] === 4 && c[2] === 1);
    expect(rates.length).toBeGreaterThan(5);
    expect(s.of('setSensorValue')).toContainEqual(['setSensorValue', 4, 0, 90]);
    for (let i = 0; i < 60; i++) t.frame(20);
    expect(t.c.sensors[3].gyroRate).toBe(0);
    t.c.dispose();
  });

  it('measures fps, LCD pushes, real-time ratio and instructions/s', () => {
    const t = setup();
    t.c.start(rbf, 'p');
    const s = t.sim();
    t.frame(16);
    for (let i = 0; i < 125; i++) {
      if (i % 6 === 0) s.pushes++;
      t.frame(16);
    }
    const st = t.c.stats;
    expect(st.windowMs).toBeGreaterThanOrEqual(1000);
    expect(st.uiFps).toBeCloseTo(62.5, 0);
    expect(st.lcdPushesPerSec).toBeGreaterThan(9);
    expect(st.lcdPushesPerSec).toBeLessThan(12);
    expect(st.realtimeRatio).toBeCloseTo(1, 2);
    expect(st.instructionsPerSec).toBeCloseTo(1e5, -3);
    expect(st.clampedFrames).toBe(0);
    expect(t.c.snapshot().stats.uiFps).toBe(st.uiFps);
    t.c.dispose();
  });

  it('turns the idle dial locally and applies it at start', () => {
    const t = setup();
    t.c.grabMotor(3);
    t.c.turnMotor(3, -720);
    t.c.releaseMotor(3);
    expect(t.c.motors[3].deg).toBe(-720);
    expect(t.sims).toHaveLength(0);
    t.c.start(rbf, 'p');
    expect(t.sim().of('setMotorPosition')).toContainEqual(['setMotorPosition', 3, -720]);
    t.c.dispose();
  });
});
