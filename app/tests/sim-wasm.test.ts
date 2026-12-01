// The controller driving the real WASM VM (ev3-vm) with the fishing example: start screen,
// CENTER starts the game, turning motor B by hand moves player 1's hook line on the LCD.
import { beforeAll, describe, expect, it } from 'vitest';
import { core } from '../src/lib/core';
import type { Ports } from '../src/lib/types';
import type { Settings } from '../src/lib/state.svelte';
import { SimController } from '../src/lib/sim/controller.svelte';
import { LCD_W, darkPixels } from '../src/lib/sim/lcd';
import { example, loadCore } from './setup-core';

beforeAll(loadCore);

function harness() {
  const ports: Ports = { motors: ['none', 'large', 'large', 'none'], sensors: ['touch', 'touch', 'none', 'none'] };
  const settings: Settings = { fontBmps: [null, null, null, null], lcdScale: 0, sound: false, editorFontSize: 15, theme: 'system' };
  let pending: ((t: number) => void) | null = null;
  let wall = 0;
  const c = new SimController({
    requestFrame: (cb) => {
      pending = cb;
      return 1;
    },
    cancelFrame: () => {
      pending = null;
    },
    now: () => performance.now(),
    sound: { unlock() {}, handle() {}, silence() {} },
    ports: () => ports,
    settings: () => settings,
    onVisibility: () => () => {},
  });
  /** runs `seconds` of 60 fps frames */
  const run = (seconds: number) => {
    const n = Math.round(seconds * 60);
    for (let i = 0; i < n; i++) {
      wall += 1000 / 60;
      const f = pending;
      pending = null;
      if (!f) return;
      f(wall);
    }
  };
  return { c, run, ports };
}

/** dark pixels of LCD column x in rows y0..y1 */
function column(lcd: Uint8Array, x: number, y0: number, y1: number): number {
  let n = 0;
  for (let y = y0; y <= y1; y++) n += lcd[y * LCD_W + x];
  return n;
}

describe('simulator with the real VM', () => {
  it('runs fishing in (virtual) real time; motor B moves the hook line', () => {
    const comp = core.compile(example('fishing'), 'en');
    expect(comp.ok).toBe(true);
    const { c, run } = harness();
    c.start(comp.rbf!, 'fishing');
    run(1);
    expect(c.status).toBe('running');
    expect(c.time).toBeGreaterThan(0.95);
    expect(c.time).toBeLessThan(1.05);
    expect(darkPixels(c.lcd)).toBeGreaterThan(100); // FISH DUEL title screen

    // CENTER starts the round (wait until pressed, wait until released)
    c.pressButton('enter', true);
    run(0.2);
    c.pressButton('enter', false);
    run(0.5);
    // hook 1 at depth 0: rows 23..31 of column 44 are empty (the fish never swims there)
    expect(column(c.lcd, 44, 23, 31)).toBe(0);

    // turn motor B by hand to 150° -> d1 = 50 -> the line reaches row 72
    const v0 = c.lcdVersion;
    c.grabMotor(1);
    for (let d = 0; d <= 150; d += 10) {
      c.turnMotor(1, d);
      run(1 / 60);
    }
    run(0.5);
    expect(c.motors[1].deg).toBe(150);
    expect(c.lcdVersion).toBeGreaterThan(v0);
    expect(column(c.lcd, 44, 23, 31)).toBe(9);
    // player 2's line did not move
    expect(column(c.lcd, 134, 23, 31)).toBe(0);
    c.releaseMotor(1);
    run(0.3);
    expect(Math.abs(c.motors[1].deg - 150)).toBeLessThan(5);

    run(1.2); // complete a statistics window
    expect(c.stats.realtimeRatio).toBeGreaterThan(0.95);
    expect(c.stats.realtimeRatio).toBeLessThan(1.05);
    expect(c.stats.lcdPushesPerSec).toBeGreaterThan(5);
    expect(c.stats.lcdPushesPerSec).toBeLessThanOrEqual(10.5);
    expect(c.stats.instructionsPerSec).toBeGreaterThan(1000);

    c.stop();
    expect(c.status).toBe('idle');
    c.dispose();
  });

  it('BACK ends the program and keeps the last screen', () => {
    const comp = core.compile(example('motor_touch'), 'en');
    expect(comp.ok).toBe(true);
    const { c, run, ports } = harness();
    ports.sensors[0] = 'touch';
    c.setSensorInput(1, { touchLatched: true });
    c.start(comp.rbf!, 'motor_touch');
    run(1);
    expect(c.motors[1].power).toBe(50); // touch 1 held -> motor.B.on(50)
    expect(c.motors[1].deg).toBeGreaterThan(100);
    expect(c.led).toBe(1); // light.green()
    c.setSensorInput(1, { touchLatched: false });
    run(0.3);
    expect(c.led).toBe(3); // light.orange()
    const pixels = darkPixels(c.lcd);
    expect(pixels).toBeGreaterThan(20);
    c.pressButton('back', true);
    run(0.1);
    c.pressButton('back', false);
    run(0.5);
    expect(c.status).toBe('finished');
    expect(darkPixels(c.lcd)).toBeGreaterThan(0);
    c.stop();
    c.dispose();
  });

  it('reset state: motor and touch back to the start, the program keeps running', () => {
    const comp = core.compile(example('motor_touch'), 'en');
    expect(comp.ok).toBe(true);
    const { c, run, ports } = harness();
    ports.sensors[0] = 'touch';
    c.setSensorInput(1, { touchLatched: true });
    c.start(comp.rbf!, 'motor_touch');
    run(1);
    expect(c.motors[1].power).toBe(50);
    expect(c.motors[1].deg).toBeGreaterThan(100);
    const t0 = c.time;
    c.resetState();
    expect(c.motors[1]).toMatchObject({ deg: 0, power: 0, running: false });
    expect(c.sensors[0].touchLatched).toBe(false);
    expect(c.led).toBe(7); // default light while a program runs (green pulse)
    run(0.5);
    expect(c.status).toBe('running');
    expect(c.time).toBeGreaterThan(t0 + 0.45);
    expect(Math.abs(c.motors[1].deg)).toBeLessThan(1); // touch released -> motor.B.off()
    expect(c.led).toBe(3); // the program set light.orange() again
    expect(darkPixels(c.lcd)).toBeGreaterThan(20); // the program's screen is kept
    c.setSensorInput(1, { touchHeld: true });
    run(0.5);
    expect(c.motors[1].deg).toBeGreaterThan(50);
    c.resetMotor(1);
    expect(c.motors[1].deg).toBe(0);
    c.stop();
    c.dispose();
  });
});
