// The brick connection of the web version: USB through WebHID (the EV3 is a HID device, no driver)
// and Bluetooth through Web Serial (the paired brick's serial port). WiFi needs UDP and TCP
// sockets, which web pages do not have. The protocol is the Rust one of the desktop app
// (crates/ev3-link), run by `BrickOp` in the WASM core; this file only moves packets.
import { BrickOp } from '../../wasm/pkg/ev3_wasm.js';
import { t } from '../i18n';
import { brickState } from './brickState.svelte';
import type { BrickApi, BrickFile, BrickInfo, BrickList, BrickPorts, BrickSystemInfo } from './types';

// The parts of WebHID and Web Serial used here (TypeScript's DOM library has neither).
export interface HidDevice extends EventTarget {
  readonly opened: boolean;
  readonly vendorId: number;
  readonly productId: number;
  open(): Promise<void>;
  close(): Promise<void>;
  sendReport(id: number, data: BufferSource): Promise<void>;
}
export interface Hid extends EventTarget {
  getDevices(): Promise<HidDevice[]>;
  requestDevice(o: { filters: { vendorId: number; productId: number }[] }): Promise<HidDevice[]>;
}
export interface SerialPortLike extends EventTarget {
  readonly readable: ReadableStream<Uint8Array> | null;
  readonly writable: WritableStream<Uint8Array> | null;
  open(o: { baudRate: number; bufferSize?: number }): Promise<void>;
  close(): Promise<void>;
}
export interface SerialLike extends EventTarget {
  getPorts(): Promise<SerialPortLike[]>;
  requestPort(): Promise<SerialPortLike>;
}

const EV3 = { vendorId: 0x0694, productId: 0x0005 };
const REPORT_SIZE = 1024;
const USB_TIMEOUT = 5000;
const SERIAL_TIMEOUT = 8000;

class BrickError extends Error {
  constructor(
    readonly code: string,
    detail = '',
  ) {
    super(t(`desktop.err.${code}`, { detail }));
  }
}

/** Cuts received bytes into packets by their size prefix (2 bytes, little endian). */
export class Packets {
  private buf = new Uint8Array(0);
  /** `padded`: a packet starts at the start of a chunk and the chunk's rest is filling (USB reports). */
  constructor(private padded: boolean) {}

  push(chunk: Uint8Array): Uint8Array[] {
    const all = new Uint8Array(this.buf.length + chunk.length);
    all.set(this.buf);
    all.set(chunk, this.buf.length);
    this.buf = all;
    const out: Uint8Array[] = [];
    while (this.buf.length >= 2) {
      const n = (this.buf[0] | (this.buf[1] << 8)) + 2;
      if (this.buf.length < n) break;
      out.push(this.buf.slice(0, n));
      this.buf = this.padded ? new Uint8Array(0) : this.buf.slice(n);
    }
    return out;
  }
}

/** Received packets, waited for one at a time. */
class Inbox {
  private queue: Uint8Array[] = [];
  private waiter: ((p: Uint8Array | null) => void) | null = null;
  lost = false;

  put(p: Uint8Array): void {
    if (this.waiter) this.waiter(p);
    else this.queue.push(p);
  }
  /** The link is gone: whoever waits stops waiting. */
  fail(): void {
    this.lost = true;
    this.waiter?.(null);
  }
  /** The next packet, or null after `ms` without one. */
  take(ms: number): Promise<Uint8Array | null> {
    const p = this.queue.shift();
    if (p) return Promise.resolve(p);
    if (this.lost) return Promise.resolve(null);
    return new Promise((resolve) => {
      const done = (v: Uint8Array | null) => {
        clearTimeout(timer);
        this.waiter = null;
        resolve(v);
      };
      const timer = setTimeout(() => done(null), ms);
      this.waiter = done;
    });
  }
}

interface Link {
  readonly inbox: Inbox;
  readonly timeout: number;
  send(packet: Uint8Array): Promise<void>;
  close(): Promise<void>;
}

async function openHid(hid: Hid, dev: HidDevice): Promise<Link> {
  const inbox = new Inbox();
  const packets = new Packets(true);
  const onReport = (e: Event) => {
    const d = (e as Event & { data: DataView }).data;
    for (const p of packets.push(new Uint8Array(d.buffer, d.byteOffset, d.byteLength))) inbox.put(p);
  };
  const onGone = (e: Event) => {
    if ((e as Event & { device: HidDevice }).device === dev) inbox.fail();
  };
  if (!dev.opened) await dev.open();
  dev.addEventListener('inputreport', onReport);
  hid.addEventListener('disconnect', onGone);
  return {
    inbox,
    timeout: USB_TIMEOUT,
    async send(packet) {
      for (let at = 0; at < packet.length; at += REPORT_SIZE) {
        const report = new Uint8Array(REPORT_SIZE);
        report.set(packet.subarray(at, at + REPORT_SIZE));
        await dev.sendReport(0, report);
      }
    },
    async close() {
      dev.removeEventListener('inputreport', onReport);
      hid.removeEventListener('disconnect', onGone);
      await dev.close().catch(() => {});
    },
  };
}

async function openSerial(port: SerialPortLike): Promise<Link> {
  const inbox = new Inbox();
  const packets = new Packets(false);
  await port.open({ baudRate: 115200, bufferSize: 16384 });
  const reader = port.readable!.getReader();
  const writer = port.writable!.getWriter();
  const reading = (async () => {
    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        for (const p of packets.push(value)) inbox.put(p);
      }
    } catch {
      /* the port is gone */
    }
    inbox.fail();
    reader.releaseLock();
  })();
  return {
    inbox,
    timeout: SERIAL_TIMEOUT,
    send: (packet) => writer.write(packet),
    async close() {
      await reader.cancel().catch(() => {});
      await reading;
      writer.releaseLock();
      await port.close().catch(() => {});
    },
  };
}

/** One page at a time: two tabs on the same brick would read each other's answers. */
async function claimBrick(): Promise<(() => void) | null> {
  const locks = globalThis.navigator?.locks;
  if (!locks) return () => {};
  return new Promise((resolve) => {
    void locks.request('ev3studio.brick', { ifAvailable: true }, (lock) => {
      if (!lock) {
        resolve(null);
        return;
      }
      return new Promise<void>((release) => resolve(release));
    });
  });
}

/** The brick of the web version, or null when this browser has neither WebHID nor Web Serial. */
export function webBrick(nav: { hid?: Hid; serial?: SerialLike }): BrickApi | null {
  const { hid, serial } = nav;
  if (!hid && !serial) return null;

  /** devices this page may use, by the id given to the dialog */
  const ids = new Map<HidDevice | SerialPortLike, string>();
  let serials = 0;
  let link: Link | null = null;
  let release = () => {};
  let counter = 0;
  /** operations running or waiting for the link */
  let jobs = 0;
  let last: Promise<unknown> = Promise.resolve();

  function describe(dev: HidDevice | SerialPortLike, kind: 'usb' | 'serial'): BrickInfo {
    let id = ids.get(dev);
    if (!id) ids.set(dev, (id = `${kind}-${ids.size + 1}`));
    if (kind === 'usb') return { kind, id, name: 'EV3' };
    return { kind, id, name: t('web.serial_name', { n: ++serials }) };
  }

  async function drop(): Promise<void> {
    const l = link;
    link = null;
    brickState.connected = false;
    brickState.name = '';
    await l?.close();
    release();
    release = () => {};
  }

  /** Runs one brick operation to its end (see BrickOp in crates/ev3-wasm/src/brick.rs). */
  async function perform(cmd: Record<string, unknown>, data: Uint8Array): Promise<{ ok: unknown; bytes: Uint8Array }> {
    if (!link) throw new BrickError('not_connected');
    const l = link;
    const op = new BrickOp(JSON.stringify(cmd), data, counter);
    try {
      while (!op.step()) {
        for (let p = op.packet(); p; p = op.packet()) {
          try {
            await l.send(p);
          } catch {
            l.inbox.fail();
          }
        }
        const r = await l.inbox.take(l.timeout);
        if (r) op.reply(r);
        else if (l.inbox.lost) {
          if (link === l) await drop();
          throw new BrickError('link_lost');
        } else op.timed_out();
      }
      counter = op.next_counter();
      const r = JSON.parse(op.result()) as { ok?: unknown; error?: { code: string; detail: string } };
      if (r.error) throw new BrickError(r.error.code, r.error.detail);
      return { ok: r.ok, bytes: op.bytes() };
    } finally {
      op.free();
    }
  }

  /** The brick takes one command at a time: operations queue up. */
  function queue<T>(work: () => Promise<T>): Promise<T> {
    jobs++;
    const p = last.then(work).finally(() => jobs--);
    last = p.catch(() => {});
    return p;
  }
  const NONE: Uint8Array = new Uint8Array(0);
  const run = <T>(cmd: Record<string, unknown>, data: Uint8Array = NONE) => queue(async () => (await perform(cmd, data)).ok as T);
  const read = (cmd: Record<string, unknown>) => queue(() => perform(cmd, NONE));

  return {
    ask: [...(hid ? (['usb'] as const) : []), ...(serial ? (['serial'] as const) : [])],

    async request(kind) {
      try {
        if (kind === 'usb') {
          const [d] = await hid!.requestDevice({ filters: [EV3] });
          return d ? describe(d, 'usb') : null;
        }
        return describe(await serial!.requestPort(), 'serial');
      } catch (e) {
        if ((e as Error).name === 'NotFoundError') return null; // closed without a choice
        throw new BrickError('permission', (e as Error).message);
      }
    },

    /** Only what the user already allowed; a new brick needs `request` (the browser's own list). */
    async scan() {
      brickState.warnings = [];
      serials = 0;
      const usb = ((await hid?.getDevices()) ?? []).filter((d) => d.vendorId === EV3.vendorId && d.productId === EV3.productId);
      const ports = (await serial?.getPorts()) ?? [];
      return [...usb.map((d) => describe(d, 'usb')), ...ports.map((p) => describe(p, 'serial'))];
    },

    connect: (b) =>
      queue(async () => {
        await drop();
        const dev = [...ids].find(([, id]) => id === b.id)?.[0];
        if (!dev) throw new BrickError('unknown_brick');
        const free = await claimBrick();
        if (!free) throw new BrickError('other_tab');
        release = free;
        try {
          link = b.kind === 'usb' ? await openHid(hid!, dev as HidDevice) : await openSerial(dev as SerialPortLike);
        } catch (e) {
          await drop();
          throw new BrickError(b.kind === 'usb' ? 'usb' : 'serial_open', (e as Error).message);
        }
        try {
          const r = (await perform({ op: 'connect' }, NONE)).ok as { name: string; firmware: string; battery: number };
          brickState.connected = true;
          brickState.name = r.name;
          brickState.firmware = r.firmware;
          brickState.battery = r.battery;
          return r;
        } catch (e) {
          await drop();
          throw e;
        }
      }),
    disconnect: () => queue(drop),
    async status() {
      return brickState.connected ? { connected: true, name: brickState.name } : { connected: false };
    },
    downloadAndRun: (project, program, rbf, runIt) => run<string>({ op: 'download', project, program, run: runIt }, rbf),
    stop: () => run<void>({ op: 'stop' }),
    // repeated reads of the live views never wait for a transfer
    ports: async () => (jobs ? null : run<BrickPorts>({ op: 'ports' })),
    info: () => run<BrickSystemInfo>({ op: 'info' }),
    async globals(offset, size) {
      if (jobs) return null;
      const r = await read({ op: 'globals', offset, size });
      return r.ok ? r.bytes : null;
    },
    lists: async (handles) => (jobs ? null : run<(BrickList | null)[]>({ op: 'lists', handles })),
    async screen() {
      if (jobs) return null;
      const r = await read({ op: 'screen' });
      return r.ok ? r.bytes : null;
    },
    sensorMode: (port, mode) => run<number>({ op: 'sensor_mode', port, mode }),
    files: (path) => run<BrickFile[]>({ op: 'files', path }),
    fileRead: async (path) => (await read({ op: 'file_read', path })).bytes,
    fileDelete: (path) => run<void>({ op: 'file_delete', path }),
    runPath: (path) => run<void>({ op: 'run_path', path }),
  };
}
