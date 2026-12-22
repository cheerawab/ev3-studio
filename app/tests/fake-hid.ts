// A pretend EV3 behind a pretend `navigator.hid`: takes 1024-byte reports and answers the few
// commands the tests need, written from the protocol description (not from our Rust code).
export class FakeBrick extends EventTarget {
  opened = false;
  vendorId = 0x0694;
  productId = 0x0005;
  files = new Map<string, number[]>();
  /** first byte code of every direct command */
  direct: number[] = [];
  reports: number[] = [];
  silent = false;
  /** Bluetooth: answers go here as plain packets */
  onBytes: ((b: Uint8Array) => void) | null = null;
  private open_: { path: string; size: number } | null = null;

  async open() {
    this.opened = true;
  }
  async close() {
    this.opened = false;
  }
  async sendReport(id: number, data: BufferSource) {
    if (!this.opened) throw new Error('not open');
    const d = new Uint8Array(data as ArrayBuffer);
    this.reports.push(id, d.length);
    const size = d[0] | (d[1] << 8);
    const answer = this.answer(d.slice(2, 2 + size));
    if (this.silent) return;
    if (this.onBytes) {
      this.onBytes(new Uint8Array([answer.length + 2, (answer.length + 2) >> 8, d[2], d[3], ...answer]));
      return;
    }
    const r = new Uint8Array(1024).fill(0xee); // filling that must be ignored
    r.set([answer.length + 2, (answer.length + 2) >> 8, d[2], d[3], ...answer]);
    setTimeout(() => this.dispatchEvent(Object.assign(new Event('inputreport'), { data: new DataView(r.buffer) })), 0);
  }
  /** `b`: counter (2), type, body; the reply from its type byte on */
  private answer(b: Uint8Array): number[] {
    if (b[2] === 0x00) {
      const globals = new Array<number>((b[3] | (b[4] << 8)) & 0x3ff).fill(1);
      this.direct.push(b[5]);
      return [0x02, ...globals];
    }
    const cmd = b[3];
    const text = (from: number) => new TextDecoder().decode(b.slice(from, b.indexOf(0, from)));
    if (cmd === 0x9b) return [0x05, cmd, 0x07]; // the folder is there already
    if (cmd === 0x92) {
      const size = new DataView(b.buffer, b.byteOffset + 4, 4).getUint32(0, true);
      this.open_ = { path: text(8), size };
      this.files.set(this.open_.path, []);
      return [0x03, cmd, 0x00, 5];
    }
    if (cmd === 0x93 && this.open_ && b[4] === 5) {
      const f = this.files.get(this.open_.path)!;
      f.push(...b.slice(5));
      return [0x03, cmd, f.length >= this.open_.size ? 0x08 : 0x00, 5];
    }
    return [0x05, cmd, 0x0a];
  }
}

export class FakeHid extends EventTarget {
  allowed: FakeBrick[] = [];
  constructor(readonly plugged: FakeBrick[]) {
    super();
  }
  async getDevices() {
    return this.allowed;
  }
  async requestDevice() {
    this.allowed = this.plugged.slice(0, 1);
    return this.allowed;
  }
  unplug(device: FakeBrick) {
    this.dispatchEvent(Object.assign(new Event('disconnect'), { device }));
  }
}

/** The same brick behind a pretend Bluetooth serial port: a byte stream that arrives in pieces. */
export class FakeSerialPort extends EventTarget {
  readable: ReadableStream<Uint8Array> | null = null;
  writable: WritableStream<Uint8Array> | null = null;
  private out: ReadableStreamDefaultController<Uint8Array> | null = null;
  constructor(readonly ev3: FakeBrick) {
    super();
  }
  async open() {
    await this.ev3.open();
    this.readable = new ReadableStream({ start: (c) => void (this.out = c) });
    this.writable = new WritableStream({ write: (p) => this.ev3.sendReport(0, p as Uint8Array<ArrayBuffer>) });
    this.ev3.onBytes = (b) => {
      for (let i = 0; i < b.length; i += 7) this.out!.enqueue(b.slice(i, i + 7));
    };
  }
  /** like a real port: refuses while a reader or writer still holds it */
  async close() {
    if (this.readable!.locked || this.writable!.locked) throw new Error('locked');
    await this.ev3.close();
    this.readable = this.writable = null;
  }
  /** switched off or out of range */
  lose() {
    this.out!.error(new Error('lost'));
  }
}

export class FakeSerial extends EventTarget {
  allowed: FakeSerialPort[] = [];
  constructor(readonly port: FakeSerialPort) {
    super();
  }
  async getPorts() {
    return this.allowed;
  }
  async requestPort() {
    this.allowed = [this.port];
    return this.port;
  }
}
