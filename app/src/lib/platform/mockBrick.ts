// A pretend brick for the development page in a browser (`npm run dev`, address ending in
// `?mockbrick`): lets the connect dialog, the automatic connection and the live view be tried
// without the desktop app or a brick. Never part of a release build (see browser.ts).
import type { BrickApi, BrickInfo, BrickPorts } from './types';
import { brickState } from './brickState.svelte';

const INFO: BrickInfo = { kind: 'usb', id: 'mock', name: 'EV3 Mock', detail: '?mockbrick' };

export function mockBrick(now: () => number = () => Date.now()): BrickApi {
  let connected = false;
  const t0 = now();
  /** the program started last (null = none runs) */
  let running: string | null = null;
  const modes = [0, 0, 2, 0];
  const files = new Map<string, Uint8Array>([
    ['../prjs/Demo/Demo.rbf', new Uint8Array(1234)],
    ['../prjs/Demo/icon.rgf', new Uint8Array(77)],
    ['../prjs/fish_duel_dx/fish_duel_dx.rbf', new Uint8Array(95554)],
  ]);
  const need = () => {
    if (!connected) throw new Error('not connected');
  };
  const secs = () => (now() - t0) / 1000;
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
    async downloadAndRun(project, program, rbf, run) {
      need();
      const path = `../prjs/${project}/${program}.rbf`;
      files.set(path, rbf);
      if (run) running = path;
      return path;
    },
    async stop() {
      running = null;
    },
    async ports(): Promise<BrickPorts | null> {
      need();
      const s = secs();
      const value = [Math.floor(s) % 2, 0, modes[2] === 2 ? Math.floor(s / 2) % 8 : Math.round(40 + 30 * Math.sin(s)), Math.round((30 + 20 * Math.sin(s)) * 10) / 10];
      return {
        sensors: [
          { type: 16, mode: modes[0], value: value[0] },
          { type: 126, mode: 0, value: 0 },
          { type: 29, mode: modes[2], value: value[2] },
          { type: 30, mode: modes[3], value: modes[3] === 1 ? Math.round(value[3] / 0.254) / 10 : value[3] },
        ],
        motors: [
          { type: 126, speed: 0, degrees: 0 },
          { type: 7, speed: 0, degrees: 90 },
          { type: 7, speed: 35, degrees: Math.round(-1240 + 210 * s) },
          { type: 126, speed: 0, degrees: 0 },
        ],
        battery: { voltage: 7.8, level_percent: 80 },
        state: { buttons: [false, Math.floor(s / 3) % 2 === 1, false, false, false, false], program: running ? 0x10 : 0x40, running: running !== null },
      };
    },
    async info() {
      need();
      return {
        hardware: 'V0.60',
        os: 'Linux 2.6.33-rc4',
        firmware_build: '1803051258',
        battery_current: 0.18,
        battery_temp: 2.5,
        motor_current: 0.05,
        memory_total_kb: 5000,
        memory_free_kb: 4321,
        sd_present: false,
        sd_total_kb: 0,
        sd_free_kb: 0,
        volume: 80,
        sleep_minutes: 30,
      };
    },
    async globals(offset, size) {
      need();
      if (!running) return null;
      // a pretend memory: every 4 bytes a float that counts, so numbers move
      const out = new Uint8Array(size);
      const v = new DataView(out.buffer);
      for (let i = 0; i + 4 <= size; i += 4) v.setFloat32(i, Math.floor(secs() * 2) + (offset + i) / 4, true);
      return out;
    },
    async lists(handles) {
      need();
      if (!running) return handles.map(() => null);
      const n = Math.floor(secs()) % 4;
      return handles.map((h) => ({ length: 3 + (h % 30), items: Array.from({ length: Math.min(16, 3 + (h % 30)) }, (_, i) => h + i + n) }));
    },
    async screen() {
      need();
      // a frame with a bar that moves
      const out = new Uint8Array(178 * 128);
      const x0 = Math.floor(secs() * 20) % 150;
      for (let y = 0; y < 128; y++) for (let x = 0; x < 178; x++) out[y * 178 + x] = y < 2 || y > 125 || x < 2 || x > 175 || (y > 56 && y < 72 && x >= x0 && x < x0 + 28) ? 1 : 0;
      return out;
    },
    async sensorMode(port, mode) {
      need();
      modes[port - 1] = mode;
      return 0;
    },
    async files(path) {
      need();
      const dir = path.replace(/\/+$/, '') + '/';
      const seen = new Map<string, { name: string; is_dir: boolean; size: number }>();
      for (const [p, data] of files) {
        if (!p.startsWith(dir)) continue;
        const rest = p.slice(dir.length);
        const name = rest.split('/')[0];
        seen.set(name, rest.includes('/') ? { name, is_dir: true, size: 0 } : { name, is_dir: false, size: data.length });
      }
      return [...seen.values()];
    },
    async fileRead(path) {
      need();
      const f = files.get(path);
      if (!f) throw new Error('not found');
      return f;
    },
    async fileDelete(path) {
      need();
      files.delete(path);
    },
    async runPath(path) {
      need();
      if (!files.has(path)) throw new Error('not found');
      running = path;
    },
  };
}
