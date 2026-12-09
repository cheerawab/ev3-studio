import { describe, expect, it } from 'vitest';
import type { BrickApi, BrickInfo } from '../src/lib/platform/types';
import { auto, autoConnect, connectIfOnly, onlyBrick, setAutoConnect } from '../src/lib/platform/autoConnect.svelte';

const usb: BrickInfo = { kind: 'usb', id: 'u1', name: 'EV3' };
const wifi: BrickInfo = { kind: 'wifi', id: 'w1', name: 'Robo' };
const buds: BrickInfo = { kind: 'serial', id: '/dev/cu.RedmiBuds6Lite', name: 'RedmiBuds6Lite' };
const bt: BrickInfo = { kind: 'serial', id: '/dev/cu.EV3-SerialPort', name: 'EV3-SerialPort' };

function fake(found: BrickInfo[], connected = false) {
  const calls: string[] = [];
  const api = {
    scan: async () => (calls.push('scan'), found),
    connect: async (b: BrickInfo) => (calls.push(`connect ${b.id}`), { name: b.name, firmware: 'V1.10E', battery: 80 }),
    status: async () => ({ connected }),
  } as unknown as BrickApi;
  return { api, calls };
}

describe('connecting by itself to the only EV3', () => {
  it('picks the brick only when there is exactly one', () => {
    expect(onlyBrick([usb])).toBe(usb);
    expect(onlyBrick([wifi, buds])).toBe(wifi); // other Bluetooth devices do not count
    expect(onlyBrick([usb, wifi])).toBeNull();
    expect(onlyBrick([])).toBeNull();
    expect(onlyBrick([buds])).toBeNull();
    expect(onlyBrick([buds, bt])).toBe(bt); // a serial port named EV3, nothing else found
    expect(onlyBrick([bt, { ...bt, id: '/dev/cu.EV3-2' }])).toBeNull();
    expect(onlyBrick([usb, bt])).toBe(usb);
  });

  it('searches and connects; does nothing when connected, when several are there, or switched off', async () => {
    let f = fake([usb, buds]);
    expect(await autoConnect(f.api)).toBe('EV3');
    expect(f.calls).toEqual(['scan', 'connect u1']);
    f = fake([usb], true);
    expect(await autoConnect(f.api)).toBeNull();
    expect(f.calls).toEqual([]);
    f = fake([usb, wifi]);
    expect(await autoConnect(f.api)).toBeNull();
    expect(f.calls).toEqual(['scan']);
    setAutoConnect(false);
    f = fake([usb]);
    expect(await autoConnect(f.api)).toBeNull();
    expect(await connectIfOnly(f.api, [usb])).toBeNull();
    expect(f.calls).toEqual([]);
    setAutoConnect(true);
    expect(auto.searching).toBe(false);
  });

  it('runs one search at a time and swallows a failed connection', async () => {
    const f = fake([usb]);
    const [a, b] = await Promise.all([autoConnect(f.api), autoConnect(f.api)]);
    expect([a, b]).toEqual(['EV3', 'EV3']);
    expect(f.calls).toEqual(['scan', 'connect u1']);
    const bad = { scan: async () => [usb], status: async () => ({ connected: false }), connect: async () => Promise.reject(new Error('usb')) } as unknown as BrickApi;
    expect(await autoConnect(bad)).toBeNull();
  });
});
