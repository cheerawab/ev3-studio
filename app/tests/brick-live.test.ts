import { describe, expect, it } from 'vitest';
import type { BrickPorts } from '../src/lib/platform/types';
import { LivePoller, POLL_MS, RETRY_MS, deviceName, motorDevice, present, sensorDevice, sensorText } from '../src/lib/platform/brickLive.svelte';
import { t } from '../src/lib/i18n';

const tr = (k: string, a?: Record<string, string | number>) => t(k, a, 'en');

function snapshot(): BrickPorts {
  return {
    sensors: [1, 2, 3, 4].map(() => ({ type: 126, mode: 0, value: 0 })),
    motors: [0, 1, 2, 3].map(() => ({ type: 126, speed: 0, degrees: 0 })),
    battery: { voltage: 7.8, level_percent: 80 },
  };
}

describe('brick live view: what the numbers mean', () => {
  it('names devices', () => {
    expect(deviceName(7, tr)).toBe(tr('sim.dev.large'));
    expect(deviceName(8, tr)).toBe(tr('sim.dev.medium'));
    expect(deviceName(16, tr)).toBe(tr('sim.dev.touch'));
    expect(deviceName(33, tr)).toBe(tr('sim.dev.infrared'));
    expect(deviceName(126, tr)).toBe('nothing');
    expect(deviceName(127, tr)).toBe('not recognised');
    expect(deviceName(125, tr)).toBe('identifying');
    expect(deviceName(5, tr)).toBe('NXT ultrasonic');
    expect(deviceName(99, tr)).toBe('device 99');
    expect([present(7), present(126), present(127), present(0)]).toEqual([true, false, false, false]);
  });

  it('maps types to the simulator port settings, leaving alone what it does not know', () => {
    expect([motorDevice(7), motorDevice(8), motorDevice(126), motorDevice(127)]).toEqual(['large', 'medium', 'none', null]);
    expect([sensorDevice(16), sensorDevice(29), sensorDevice(30), sensorDevice(32), sensorDevice(33), sensorDevice(126), sensorDevice(5)]).toEqual([
      'touch',
      'color',
      'ultrasonic',
      'gyro',
      'infrared',
      'none',
      null,
    ]);
  });

  it('reads a sensor value in the mode the sensor is in', () => {
    expect(sensorText({ type: 16, mode: 0, value: 1 }, tr)).toEqual(['touch', 'pressed']);
    expect(sensorText({ type: 16, mode: 0, value: 0 }, tr)).toEqual(['touch', 'released']);
    expect(sensorText({ type: 29, mode: 0, value: 37 }, tr)).toEqual(['reflected', '37%']);
    expect(sensorText({ type: 29, mode: 2, value: 5 }, tr)).toEqual(['colour', tr('sim.color.5')]);
    expect(sensorText({ type: 30, mode: 0, value: 23.44 }, tr)).toEqual(['distance', `23.4 ${tr('sim.unit.cm')}`]);
    expect(sensorText({ type: 30, mode: 0, value: 255 }, tr)).toEqual(['distance', `255 ${tr('sim.unit.cm')}`]);
    expect(sensorText({ type: 32, mode: 0, value: -90 }, tr)).toEqual(['angle', '-90°']);
    expect(sensorText({ type: 33, mode: 0, value: 42 }, tr)).toEqual(['proximity', '42']);
    expect(sensorText({ type: 32, mode: 3, value: 1.25 }, tr)).toEqual(['mode 3', '1.3']);
    expect(sensorText({ type: 4, mode: 0, value: NaN }, tr)).toEqual(['mode 0', '-']);
  });
});

describe('brick live view: polling', () => {
  function rig() {
    const timers: { cb: () => void; ms: number }[] = [];
    const got: BrickPorts[] = [];
    const errors: string[] = [];
    const st = { wanted: true, reads: 0, next: (): Promise<BrickPorts | null> => Promise.resolve(snapshot()) };
    const poller = new LivePoller({
      read: () => {
        st.reads++;
        return st.next();
      },
      wanted: () => st.wanted,
      setTimer: (cb, ms) => {
        const tm = { cb, ms };
        timers.push(tm);
        return tm;
      },
      clearTimer: (id) => {
        const i = timers.indexOf(id as { cb: () => void; ms: number });
        if (i >= 0) timers.splice(i, 1);
      },
      onData: (d) => got.push(d),
      onError: (m) => errors.push(m),
    });
    const settle = () => new Promise((r) => setTimeout(r, 0));
    const fire = () => timers.shift()!.cb();
    return { poller, timers, got, errors, st, settle, fire };
  }

  it('reads one at a time and again a moment after each answer', async () => {
    const r = rig();
    r.poller.kick();
    r.poller.kick(); // a second kick while reading does nothing
    await r.settle();
    expect(r.st.reads).toBe(1);
    expect(r.got.length).toBe(1);
    expect(r.timers.map((x) => x.ms)).toEqual([POLL_MS]);
    r.poller.kick(); // nor while waiting for the next turn
    expect(r.st.reads).toBe(1);
    r.fire();
    await r.settle();
    expect(r.st.reads).toBe(2);
  });

  it('skips a busy link, waits longer after an error, stops when not wanted', async () => {
    const r = rig();
    r.st.next = () => Promise.resolve(null);
    r.poller.kick();
    await r.settle();
    expect(r.got.length).toBe(0);
    expect(r.timers[0].ms).toBe(POLL_MS);
    r.st.next = () => Promise.reject(new Error('no answer'));
    r.fire();
    await r.settle();
    expect(r.errors).toEqual(['no answer']);
    expect(r.timers[0].ms).toBe(RETRY_MS);
    r.st.wanted = false;
    r.fire();
    await r.settle();
    expect(r.st.reads).toBe(2);
    expect(r.timers.length).toBe(0);
    // wanted again: a kick starts it
    r.st.wanted = true;
    r.st.next = () => Promise.resolve(snapshot());
    r.poller.kick();
    await r.settle();
    expect(r.got.length).toBe(1);
    r.poller.stop();
    expect(r.timers.length).toBe(0);
  });
});
