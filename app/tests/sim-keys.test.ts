import { describe, expect, it } from 'vitest';
import type { Ports } from '../src/lib/types';
import type { MotorView } from '../src/lib/sim/controller.svelte';
import { defaultInputs, type SensorInputs } from '../src/lib/sim/sensors';
import { KeyDriver, bindKey, defaultBindings, findSlot, isTyping, keyLabel, normalizeBindings, type KeyBindings } from '../src/lib/sim/keys.svelte';

function rig(ports?: Partial<Ports>) {
  const calls: string[] = [];
  const motors: MotorView[] = [0, 1, 2, 3].map(() => ({ deg: 0, count: 0, speed: 0, power: 0, running: false, held: false }));
  const sensors: SensorInputs[] = [0, 1, 2, 3].map(() => defaultInputs());
  const p: Ports = { motors: ['large', 'none', 'none', 'large'], sensors: ['touch', 'ultrasonic', 'color', 'gyro'], ...ports };
  const bind: KeyBindings = defaultBindings();
  let frame: ((t: number) => void) | null = null;
  let now = 0;
  const driver = new KeyDriver({
    target: {
      motors,
      sensors,
      grabMotor: (i) => {
        motors[i].held = true;
        calls.push(`grab${i}`);
      },
      turnMotor: (i, deg) => {
        motors[i].deg = deg;
      },
      releaseMotor: (i) => {
        motors[i].held = false;
        calls.push(`release${i}`);
      },
      setSensorInput: (port, patch) => {
        Object.assign(sensors[port - 1], patch);
      },
    },
    ports: () => p,
    bindings: () => bind,
    requestFrame: (cb) => {
      frame = cb;
      return 1;
    },
    cancelFrame: () => {
      frame = null;
    },
  });
  /** lets `ms` of frames (16 ms each) pass */
  const run = (ms: number) => {
    for (let t = 0; t < ms; t += 16) {
      now += 16;
      const f = frame;
      frame = null;
      f?.(now);
    }
  };
  return { driver, motors, sensors, bind, calls, run, p, waiting: () => frame !== null };
}

describe('keys bound to motors and sensors', () => {
  it('turns a motor while its key is held, at the chosen speed, and lets go on key-up', () => {
    const r = rig();
    expect(r.driver.down('KeyW')).toBe(true); // motor A forward
    r.run(16); // the first frame only starts the clock
    r.run(1008);
    expect(r.motors[0].held).toBe(true);
    expect(r.motors[0].deg).toBeGreaterThan(350);
    expect(r.motors[0].deg).toBeLessThan(370);
    expect(r.driver.up('KeyW')).toBe(true);
    expect(r.motors[0].held).toBe(false);
    expect(r.waiting()).toBe(false);
    const at = r.motors[0].deg;
    r.run(200);
    expect(r.motors[0].deg).toBe(at);
    // backward, twice as fast
    r.bind.motorSpeed = 720;
    r.driver.down('KeyQ');
    r.run(16);
    r.run(496);
    expect(r.motors[0].deg).toBeLessThan(at - 340);
    r.driver.up('KeyQ');
    expect(r.calls).toEqual(['grab0', 'release0', 'grab0', 'release0']);
  });

  it('holds the motor still while both of its keys are down', () => {
    const r = rig();
    r.driver.down('KeyU');
    r.driver.down('KeyI');
    r.run(320);
    expect(r.motors[3].deg).toBe(0);
    expect(r.motors[3].held).toBe(true);
    r.driver.up('KeyU');
    expect(r.motors[3].held).toBe(true); // the other key still holds it
    r.run(16);
    r.run(160);
    expect(r.motors[3].deg).toBeGreaterThan(40);
    r.driver.up('KeyI');
    expect(r.calls).toEqual(['grab3', 'release3']);
  });

  it('presses a touch sensor for as long as the key is down; repeats change nothing', () => {
    const r = rig();
    expect(r.driver.down('Digit1')).toBe(true);
    expect(r.driver.down('Digit1')).toBe(true); // key repeat
    expect(r.sensors[0].touchHeld).toBe(true);
    r.driver.up('Digit1');
    expect(r.sensors[0].touchHeld).toBe(false);
    expect(r.driver.up('Digit1')).toBe(false);
  });

  it('moves the other sensors: distance by time, colours by press, gyro by time', () => {
    const r = rig();
    r.driver.down('Digit2'); // ultrasonic nearer
    r.run(16);
    r.run(496);
    expect(r.sensors[1].distanceCm).toBeGreaterThan(5);
    expect(r.sensors[1].distanceCm).toBeLessThan(15);
    expect(Number.isInteger(r.sensors[1].distanceCm)).toBe(true);
    r.run(2000);
    expect(r.sensors[1].distanceCm).toBe(0);
    r.driver.up('Digit2');
    r.driver.down('Digit7'); // next colour
    r.run(500);
    expect(r.sensors[2].color).toBe(1);
    r.driver.up('Digit7');
    r.driver.down('Digit3'); // previous, twice: around the end
    r.driver.up('Digit3');
    r.driver.down('Digit3');
    r.driver.up('Digit3');
    expect(r.sensors[2].color).toBe(7);
    r.driver.down('Digit8'); // gyro to the right
    r.run(16);
    r.run(1008);
    expect(r.sensors[3].gyroAngle).toBeGreaterThan(110);
    expect(r.sensors[3].gyroAngle).toBeLessThan(130);
    r.driver.up('Digit8');
  });

  it('ignores keys of empty ports, unbound keys, and everything when switched off', () => {
    const r = rig();
    expect(r.driver.down('KeyE')).toBe(false); // motor B: nothing plugged in
    expect(r.driver.down('KeyZ')).toBe(false);
    r.bind.on = false;
    expect(r.driver.down('KeyW')).toBe(false);
    expect(r.calls).toEqual([]);
    expect(r.waiting()).toBe(false);
  });

  it('lets go of everything when the window loses the keyboard', () => {
    const r = rig();
    r.driver.down('KeyW');
    r.driver.down('Digit1');
    expect(r.driver.holding).toBe(true);
    r.driver.releaseAll();
    expect(r.motors[0].held).toBe(false);
    expect(r.sensors[0].touchHeld).toBe(false);
    expect(r.driver.holding).toBe(false);
  });
});

describe('key bindings', () => {
  it('a key sits in one place only', () => {
    const b = defaultBindings();
    bindKey(b, { kind: 'sensor', index: 0, slot: 0 }, 'KeyW');
    expect(b.motors[0]).toEqual(['KeyQ', null]);
    expect(findSlot(b, 'KeyW')).toEqual({ kind: 'sensor', index: 0, slot: 0 });
    bindKey(b, { kind: 'sensor', index: 0, slot: 0 }, null);
    expect(findSlot(b, 'KeyW')).toBeNull();
  });

  it('reads saved bindings and repairs what is wrong in them', () => {
    const d = defaultBindings();
    expect(normalizeBindings(null)).toEqual(d);
    expect(normalizeBindings('x')).toEqual(d);
    const saved = JSON.parse(JSON.stringify(d));
    saved.motors[0] = ['Space', null];
    saved.sensors[1] = ['Space', 7]; // a duplicate, and not a key
    saved.motorSpeed = 12345;
    saved.on = false;
    const n = normalizeBindings(saved);
    expect(n.on).toBe(false);
    expect(n.motorSpeed).toBe(360);
    expect(n.motors[0]).toEqual(['Space', null]);
    expect(n.sensors[1]).toEqual([null, 'Digit6']);
    expect(normalizeBindings({ motors: [1, 2] })).toEqual(d);
  });

  it('names keys by their place', () => {
    expect(keyLabel('KeyQ')).toBe('Q');
    expect(keyLabel('Digit5')).toBe('5');
    expect(keyLabel('Space')).toBe('Space');
    expect(keyLabel('ArrowLeft')).toBe('Left');
    expect(keyLabel('Numpad4')).toBe('Num 4');
    expect(keyLabel('F8')).toBe('F8');
    expect(keyLabel(null)).toBe('');
  });

  it('knows when the keyboard is busy with text', () => {
    const el = (tag: string, extra: Record<string, unknown> = {}) => ({ tagName: tag, isContentEditable: false, closest: () => null, ...extra }) as unknown as EventTarget;
    expect(isTyping(el('INPUT'))).toBe(true);
    expect(isTyping(el('TEXTAREA'))).toBe(true);
    expect(isTyping(el('DIV', { isContentEditable: true }))).toBe(true);
    expect(isTyping(el('DIV', { closest: () => ({}) }))).toBe(true);
    expect(isTyping(el('BUTTON'))).toBe(false);
    expect(isTyping(null)).toBe(false);
  });
});
