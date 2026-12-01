import { describe, expect, it } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { AngleUnwrapper, GYRO_MAX_RATE, angleDelta, gyroRateStep, mod360, pointerAngle } from '../src/lib/sim/angle';
import { ledInfo } from '../src/lib/sim/led';
import { LCD_BG, LCD_FG, LCD_H, LCD_W, darkPixels, lcdScale, lcdToRgba } from '../src/lib/sim/lcd';
import { defaultInputs, sensorValues, TYPICAL_REFLECTED, EV3_COLORS } from '../src/lib/sim/sensors';
import { sim as simStrings } from '../src/lib/i18n/sim';

describe('angle', () => {
  it('measures pointer angles clockwise from 12 o’clock', () => {
    expect(pointerAngle(0, 0, 0, -10)).toBeCloseTo(0);
    expect(pointerAngle(0, 0, 10, 0)).toBeCloseTo(90);
    expect(pointerAngle(0, 0, 0, 10)).toBeCloseTo(180);
    expect(pointerAngle(0, 0, -10, 0)).toBeCloseTo(-90);
  });

  it('takes the shortest way across ±180', () => {
    expect(angleDelta(-170, 170)).toBeCloseTo(20);
    expect(angleDelta(170, -170)).toBeCloseTo(-20);
    expect(angleDelta(180, -180)).toBeCloseTo(0);
    expect(angleDelta(10, 350)).toBeCloseTo(20);
    expect(mod360(-30)).toBe(330);
    expect(mod360(725)).toBe(5);
  });

  it('unwraps several turns in both directions', () => {
    const u = new AngleUnwrapper(100, 0);
    for (const a of [45, 90, 135, 180, -135, -90, -45, 0]) u.update(a);
    expect(u.value).toBeCloseTo(460);
    for (const a of [90, 179, -179, -90, 0]) u.update(a); // one more clockwise turn
    expect(u.value).toBeCloseTo(820);
    for (const a of [-90, 180, 90, 0, -90, 180, 90, 0]) u.update(a); // two turns back
    expect(u.value).toBeCloseTo(100);
  });

  it('starts from the dial angle (no jump when grabbing)', () => {
    const u = new AngleUnwrapper(37, 120);
    expect(u.update(130)).toBeCloseTo(47);
  });

  it('gyro rate follows the drag speed and decays to 0', () => {
    let r = 0;
    const dt = 1 / 60;
    for (let i = 0; i < 60; i++) r = gyroRateStep(r, 90 * dt, dt);
    expect(r).toBeGreaterThan(85);
    expect(r).toBeLessThanOrEqual(90.01);
    for (let i = 0; i < 60; i++) r = gyroRateStep(r, 0, dt);
    expect(r).toBe(0);
    expect(gyroRateStep(0, 100, 0.01)).toBe(GYRO_MAX_RATE);
    expect(gyroRateStep(12, 5, 0)).toBe(12);
  });
});

describe('led', () => {
  it('maps the firmware patterns', () => {
    expect(ledInfo(0)).toEqual({ color: null, mode: 'off' });
    expect(ledInfo(1)).toEqual({ color: 'green', mode: 'steady' });
    expect(ledInfo(2)).toEqual({ color: 'red', mode: 'steady' });
    expect(ledInfo(3)).toEqual({ color: 'orange', mode: 'steady' });
    expect(ledInfo(4)).toEqual({ color: 'green', mode: 'flash' });
    expect(ledInfo(5)).toEqual({ color: 'red', mode: 'flash' });
    expect(ledInfo(6)).toEqual({ color: 'orange', mode: 'flash' });
    expect(ledInfo(7)).toEqual({ color: 'green', mode: 'pulse' });
    expect(ledInfo(8)).toEqual({ color: 'red', mode: 'pulse' });
    expect(ledInfo(9)).toEqual({ color: 'orange', mode: 'pulse' });
    for (const bad of [10, -1, 1.5, NaN]) expect(ledInfo(bad).mode).toBe('off');
  });
});

describe('lcd', () => {
  const rgb = (buf: Uint8ClampedArray, w: number, x: number, y: number) => {
    const o = (y * w + x) * 4;
    return [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]];
  };

  it('converts bytes to RGBA at scale 1', () => {
    const lcd = new Uint8Array(LCD_W * LCD_H);
    lcd[0] = 1;
    lcd[LCD_W * 127 + 177] = 1;
    const out = lcdToRgba(lcd, 1);
    expect(out.length).toBe(LCD_W * LCD_H * 4);
    expect(rgb(out, LCD_W, 0, 0)).toEqual([...LCD_FG, 255]);
    expect(rgb(out, LCD_W, 1, 0)).toEqual([...LCD_BG, 255]);
    expect(rgb(out, LCD_W, 177, 127)).toEqual([...LCD_FG, 255]);
  });

  it('scales with crisp k x k blocks', () => {
    const k = 3;
    const w = LCD_W * k;
    const lcd = new Uint8Array(LCD_W * LCD_H);
    lcd[1 * LCD_W + 2] = 1; // pixel (2, 1)
    const out = lcdToRgba(lcd, k);
    expect(out.length).toBe(w * LCD_H * k * 4);
    for (let y = 0; y < 9; y++)
      for (let x = 0; x < 12; x++) {
        const inside = x >= 6 && x <= 8 && y >= 3 && y <= 5;
        expect(rgb(out, w, x, y).slice(0, 3)).toEqual(inside ? [...LCD_FG] : [...LCD_BG]);
      }
    let fg = 0;
    for (let i = 0; i < out.length; i += 4) if (out[i] === LCD_FG[0]) fg++;
    expect(fg).toBe(9);
  });

  it('reuses the output buffer and draws a blank screen for null', () => {
    const buf = new Uint8ClampedArray(LCD_W * 2 * LCD_H * 2 * 4);
    const lcd = new Uint8Array(LCD_W * LCD_H).fill(1);
    expect(lcdToRgba(lcd, 2, buf)).toBe(buf);
    expect(rgb(buf, LCD_W * 2, 355, 255)).toEqual([...LCD_FG, 255]);
    lcdToRgba(null, 2, buf);
    expect(rgb(buf, LCD_W * 2, 100, 100)).toEqual([...LCD_BG, 255]);
    expect(darkPixels(lcd)).toBe(LCD_W * LCD_H);
  });

  it('picks integer device-pixel scales', () => {
    expect(lcdScale(380, 1, 0)).toEqual({ k: 2, cssW: 356, cssH: 256 });
    expect(lcdScale(300, 1, 0).k).toBe(1);
    expect(lcdScale(372, 2, 0)).toEqual({ k: 4, cssW: 356, cssH: 256 });
    const s = lcdScale(364, 1.25, 0);
    expect(s.k).toBe(2);
    expect(s.cssW).toBeCloseTo(284.8);
    expect(lcdScale(0, 1, 0).k).toBe(1);
    expect(lcdScale(1000, 1.5, 2)).toEqual({ k: 3, cssW: 356, cssH: 256 });
    expect(lcdScale(356, NaN, 0).k).toBe(2);
  });
});

describe('sensor values', () => {
  it('maps the controls to VM modes', () => {
    const s = defaultInputs();
    expect(sensorValues('none', s)).toEqual([]);
    expect(sensorValues('touch', s)).toEqual([[0, 0]]);
    expect(sensorValues('touch', { ...s, touchLatched: true })).toEqual([[0, 1]]);
    expect(sensorValues('touch', { ...s, touchHeld: true })).toEqual([[0, 1]]);
    expect(sensorValues('color', { ...s, reflected: 130, ambient: -4, color: 5 })).toEqual([
      [0, 100],
      [1, 0],
      [2, 5],
    ]);
    const us = sensorValues('ultrasonic', { ...s, distanceCm: 127 });
    expect(us[0]).toEqual([0, 127]);
    expect(us[1][0]).toBe(1);
    expect(us[1][1]).toBeCloseTo(50);
    expect(sensorValues('infrared', { ...s, proximity: 33 })).toEqual([[0, 33]]);
    expect(sensorValues('gyro', { ...s, gyroAngle: -450, gyroRate: 12 })).toEqual([
      [0, -450],
      [1, 12],
    ]);
  });

  it('has 8 colours with typical reflected values', () => {
    expect(EV3_COLORS.map((c) => c.id)).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
    expect(TYPICAL_REFLECTED).toHaveLength(8);
  });
});

describe('sim i18n', () => {
  const zh = simStrings['zh-Hant'];
  const en = simStrings.en;

  it('has the same keys in both languages, all prefixed sim.', () => {
    expect(Object.keys(zh).sort()).toEqual(Object.keys(en).sort());
    for (const k of Object.keys(zh)) expect(k.startsWith('sim.')).toBe(true);
  });

  it('defines every key the sim components use', () => {
    const dir = fileURLToPath(new URL('../src/components/', import.meta.url));
    const files = ['Simulator.svelte', 'PortPanel.svelte', 'MotorDial.svelte', ...readdirSync(dir + 'sim').map((f) => 'sim/' + f)];
    const used = new Set<string>();
    for (const f of files) {
      const src = readFileSync(dir + f, 'utf8');
      for (const m of src.matchAll(/tr\('(sim\.[A-Za-z0-9_.]+)'/g)) used.add(m[1]);
    }
    // keys built at run time
    for (const s of ['idle', 'running', 'finished', 'error', 'paused']) used.add(`sim.status.${s}`);
    for (const d of ['none', 'large', 'medium', 'touch', 'color', 'ultrasonic', 'gyro', 'infrared']) used.add(`sim.dev.${d}`);
    for (const b of ['up', 'down', 'left', 'right', 'enter', 'back']) used.add(`sim.btn.${b}`);
    for (let c = 0; c < 8; c++) used.add(`sim.color.${c}`);
    for (const l of ['steady', 'flash', 'pulse', 'green', 'red', 'orange', 'off']) used.add(`sim.led.${l}`);
    expect(used.size).toBeGreaterThan(40);
    for (const k of used) {
      expect(zh[k], k).toBeTruthy();
      expect(en[k], k).toBeTruthy();
    }
  });
});
