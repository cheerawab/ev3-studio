// Typed wrapper around the WASM core (crates/ev3-wasm). Contract: docs/STAGE_B_CONTRACTS.md.
// Works in the browser, in Tauri's webview and in Node (vitest: initCoreSync with the bytes).
import init, * as w from '../wasm/pkg/ev3_wasm.js';
import type { BlocksDoc, Diag, Lang, Layout, Ports, SensorDevice } from './types';

export interface SimConfig {
  motorTypes: ('Large' | 'Medium')[];
  programName: string;
  fontBmps?: (Uint8Array | null)[];
  instructionsPerSecond?: number;
}

export type SimButton = 'up' | 'enter' | 'down' | 'right' | 'left' | 'back';
export type SimState = 'running' | 'finished' | 'error';

export interface SoundEvent {
  time: number;
  kind: 'Tone' | 'File' | 'RepeatFile' | 'Break';
  frequency: number;
  duration_ms: number;
  volume: number;
}

export interface Sim {
  runUntil(t: number): SimState;
  error(): string;
  time(): number;
  instructions(): number;
  lcd(): Uint8Array;
  lcdPushes(): number;
  setButton(b: SimButton, pressed: boolean): void;
  setSensor(port: 1 | 2 | 3 | 4, kind: SensorDevice): void;
  setSensorValue(port: 1 | 2 | 3 | 4, mode: number, value: number): void;
  setTouch(port: 1 | 2 | 3 | 4, pressed: boolean): void;
  setMotorPosition(port: 0 | 1 | 2 | 3, degrees: number): void;
  holdMotor(port: 0 | 1 | 2 | 3, held: boolean): void;
  /** Motors, sensors, brick buttons and status light back to their start state (program keeps running). */
  resetDevices(): void;
  resetMotor(port: 0 | 1 | 2 | 3): void;
  resetSensor(port: 1 | 2 | 3 | 4): void;
  motors(): Float64Array;
  led(): number;
  soundCount(): number;
  soundEvents(from: number): SoundEvent[];
  free(): void;
}

export interface GlobalSymbol {
  name: string;
  ty: 'Number' | 'Bool' | 'Text' | 'NumberArray';
  offset: number;
  size: number;
}

let ready = false;

/** Loads the WASM module (once). */
export async function initCore(): Promise<void> {
  if (ready) return;
  await init();
  ready = true;
}

/** Synchronous init with the module bytes (tests in Node). */
export function initCoreSync(bytes: BufferSource): void {
  if (ready) return;
  w.initSync({ module: bytes });
  ready = true;
}

function parse<T>(s: string): T {
  return JSON.parse(s) as T;
}

class SimImpl implements Sim {
  constructor(private s: w.Sim) {}
  runUntil(t: number): SimState {
    return this.s.run_until(t) as SimState;
  }
  error(): string {
    return this.s.error();
  }
  time(): number {
    return this.s.time();
  }
  instructions(): number {
    return this.s.instructions();
  }
  lcd(): Uint8Array {
    return this.s.lcd();
  }
  lcdPushes(): number {
    return this.s.lcd_pushes();
  }
  setButton(b: SimButton, pressed: boolean): void {
    this.s.set_button(b, pressed);
  }
  setSensor(port: 1 | 2 | 3 | 4, kind: SensorDevice): void {
    this.s.set_sensor(port, kind);
  }
  setSensorValue(port: 1 | 2 | 3 | 4, mode: number, value: number): void {
    this.s.set_sensor_value(port, mode, value);
  }
  setTouch(port: 1 | 2 | 3 | 4, pressed: boolean): void {
    this.s.set_touch(port, pressed);
  }
  setMotorPosition(port: 0 | 1 | 2 | 3, degrees: number): void {
    this.s.set_motor_position(port, degrees);
  }
  holdMotor(port: 0 | 1 | 2 | 3, held: boolean): void {
    this.s.hold_motor(port, held);
  }
  resetDevices(): void {
    this.s.reset_devices();
  }
  resetMotor(port: 0 | 1 | 2 | 3): void {
    this.s.reset_motor(port);
  }
  resetSensor(port: 1 | 2 | 3 | 4): void {
    this.s.reset_sensor(port);
  }
  motors(): Float64Array {
    return this.s.motors();
  }
  led(): number {
    return this.s.led();
  }
  soundCount(): number {
    return this.s.sound_count();
  }
  soundEvents(from: number): SoundEvent[] {
    return parse<SoundEvent[]>(this.s.sound_events(from));
  }
  free(): void {
    this.s.free();
  }
}

let catalogCache: unknown = null;

export const core = {
  /** Notice + licence text of the built-in Chinese glyphs (Cubic 11, SIL OFL 1.1). */
  glyphLicense(): string {
    return w.glyphLicense();
  },
  version(): string {
    return w.version();
  },

  /** Block catalog of ev3-blocks (parsed JSON, cached). */
  catalog(): unknown {
    if (catalogCache === null) catalogCache = JSON.parse(w.catalog());
    return catalogCache;
  },

  check(text: string, lang: Lang): { ok: boolean; parsed: boolean; diagnostics: Diag[] } {
    return parse(w.check(text, lang));
  },

  format(text: string, lang: Lang): { text?: string; diagnostics: Diag[] } {
    return parse(w.format(text, lang));
  },

  textToBlocks(text: string, layout: Layout | null, lang: Lang): { doc?: BlocksDoc; idMap: Record<string, string>; diagnostics: Diag[] } {
    return parse(w.text_to_blocks(text, layout ? JSON.stringify(layout) : '', lang));
  },

  blocksToText(
    doc: BlocksDoc,
    lang: Lang,
  ): { text: string; idMap: Record<string, string>; diagnostics: Diag[]; layout: Layout; error?: string } {
    return parse(w.blocks_to_text(JSON.stringify(doc), lang));
  },

  compile(text: string, lang: Lang): { rbf?: Uint8Array; ok: boolean; diagnostics: Diag[]; globals: GlobalSymbol[]; ms: number } {
    const t0 = performance.now();
    const out = w.compile(text, lang);
    const ms = performance.now() - t0;
    const j = parse<{ ok: boolean; diagnostics: Diag[]; globals: GlobalSymbol[] }>(out.json);
    const bytes = j.ok ? out.bytes : undefined;
    out.free();
    return { ...j, rbf: bytes, ms };
  },

  exportEv3(
    text: string,
    title: string,
    lang: Lang,
  ): { bytes?: Uint8Array; ok: boolean; warnings: string[]; diagnostics: Diag[]; blockCount: number; error?: string } {
    const out = w.export_ev3(text, title, lang);
    const j = parse<{ ok: boolean; warnings: string[]; diagnostics: Diag[]; blockCount: number; error?: string }>(out.json);
    const bytes = j.ok ? out.bytes : undefined;
    out.free();
    return { ...j, bytes };
  },

  importEv3(bytes: Uint8Array): { text?: string; name?: string; warnings: string[]; error?: string } {
    return parse(w.import_ev3(bytes));
  },

  inferPorts(text: string): Ports | null {
    return parse<Ports | null>(w.infer_ports(text));
  },

  newSim(rbf: Uint8Array, cfg: SimConfig): Sim {
    const f = cfg.fontBmps ?? [];
    const font = (i: number) => f[i] ?? undefined;
    const s = new w.Sim(
      rbf,
      JSON.stringify({ motorTypes: cfg.motorTypes, programName: cfg.programName, instructionsPerSecond: cfg.instructionsPerSecond }),
      font(0),
      font(1),
      font(2),
      font(3),
    );
    return new SimImpl(s);
  },
};

/** UTF-8 byte offset -> JS string (UTF-16) offset. */
export function byteToCharOffset(text: string, byteOffset: number): number {
  let bytes = 0;
  for (let i = 0; i < text.length; i++) {
    if (bytes >= byteOffset) return i;
    const c = text.charCodeAt(i);
    if (c < 0x80) bytes += 1;
    else if (c < 0x800) bytes += 2;
    else if (c >= 0xd800 && c <= 0xdbff) {
      bytes += 4;
      i++;
    } else bytes += 3;
  }
  return text.length;
}
