// A pretend brick for the development page in a browser (`npm run dev`, address ending in
// `?mockbrick`): lets the connect dialog, the automatic connection and the live view be tried
// without the desktop app or a brick. Never part of a release build (see browser.ts).
import type { BrickApi, BrickInfo, BrickPorts } from './types';
import { brickState } from './brickState.svelte';

const INFO: BrickInfo = { kind: 'usb', id: 'mock', name: 'EV3 Mock', detail: '?mockbrick' };

export function mockBrick(now: () => number = () => Date.now()): BrickApi {
  let connected = false;
  const t0 = now();
  return {
    async scan() {
      brickState.warnings = [];
      // `?mockbrick=2` finds two bricks (no automatic connection then)
      const two = typeof location !== 'undefined' && new URLSearchParams(location.search).get('mockbrick') === '2';
      return two ? [INFO, { kind: 'wifi', id: 'mock2', name: 'EV3 Mock 2' }] : [INFO];
    },
    async connect(b) {
      connected = true;
      brickState.connected = true;
      brickState.name = b.name;
      brickState.firmware = 'V1.10E';
      brickState.battery = 80;
      return { name: b.name, firmware: 'V1.10E', battery: 80 };
    },
    async disconnect() {
      connected = false;
      brickState.connected = false;
      brickState.name = '';
    },
    async status() {
      return connected ? { connected, name: brickState.name } : { connected };
    },
    async downloadAndRun(project, program) {
      if (!connected) throw new Error('not connected');
      return `../prjs/${project}/${program}.rbf`;
    },
    async stop() {},
    async ports(): Promise<BrickPorts | null> {
      if (!connected) throw new Error('not connected');
      const s = (now() - t0) / 1000;
      return {
        sensors: [
          { type: 16, mode: 0, value: Math.floor(s) % 2 },
          { type: 126, mode: 0, value: 0 },
          { type: 29, mode: 2, value: Math.floor(s / 2) % 8 },
          { type: 30, mode: 0, value: Math.round((30 + 20 * Math.sin(s)) * 10) / 10 },
        ],
        motors: [
          { type: 126, speed: 0, degrees: 0 },
          { type: 7, speed: 0, degrees: 90 },
          { type: 7, speed: 35, degrees: Math.round(-1240 + 210 * s) },
          { type: 126, speed: 0, degrees: 0 },
        ],
        battery: { voltage: 7.8, level_percent: 80 },
      };
    },
  };
}
