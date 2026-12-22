// Platform abstraction: browser (File System Access / downloads) vs. Tauri desktop (native
// dialogs, brick connection). Contract: docs/STAGE_B_CONTRACTS.md.

export interface OpenedFile {
  name: string;
  path: string | null;
  bytes: Uint8Array;
  /** Content of `<file>.layout.json` if found / picked. */
  sidecar: string | null;
}

export interface BrickInfo {
  kind: 'usb' | 'wifi' | 'serial';
  id: string;
  name: string;
  detail?: string;
}

/** What the brick has on its ports right now (`brick_ports`; type numbers of the firmware: 126 = nothing). */
export interface BrickPorts {
  /** sensor ports 1..4: device type, the mode it is in, the value in that mode */
  sensors: { type: number; mode: number; value: number }[];
  /** motor ports A..D: device type, speed -100..100, rotation in degrees as a program reads it */
  motors: { type: number; speed: number; degrees: number }[];
  battery: { voltage: number; level_percent: number };
  /** up, enter, down, right, left, back held now; the user program's status (absent when the brick refused the question) */
  state?: { buttons: boolean[]; program: number; running: boolean };
}

/** Slow-changing facts of the brick (`brick_info`). */
export interface BrickSystemInfo {
  hardware: string;
  os: string;
  firmware_build: string;
  battery_current: number;
  battery_temp: number;
  motor_current: number;
  memory_total_kb: number;
  memory_free_kb: number;
  sd_present: boolean;
  sd_total_kb: number;
  sd_free_kb: number;
  volume: number;
  sleep_minutes: number;
}

export interface BrickList {
  length: number;
  /** the first items (at most 16) */
  items: number[];
}

export interface BrickFile {
  name: string;
  is_dir: boolean;
  size: number;
}

export interface BrickApi {
  /** Web version: the links whose devices the browser must ask the user for, with `request`. */
  readonly ask?: readonly ('usb' | 'serial')[];
  /** Opens the browser's device list (only from a click); null = nothing chosen. */
  request?(kind: 'usb' | 'serial'): Promise<BrickInfo | null>;
  scan(): Promise<BrickInfo[]>;
  connect(b: BrickInfo): Promise<{ name: string; firmware: string; battery: number }>;
  disconnect(): Promise<void>;
  status(): Promise<{ connected: boolean; name?: string }>;
  /** Uploads to ../prjs/<project>/<program>.rbf and optionally starts it. Returns the brick path. */
  downloadAndRun(project: string, program: string, rbf: Uint8Array, run: boolean): Promise<string>;
  stop(): Promise<void>;
  /** The ports and the battery; null while the link is busy (a download). Throws when the link is gone. */
  ports(): Promise<BrickPorts | null>;
  info(): Promise<BrickSystemInfo>;
  /** Bytes of the running program's global variables; null = no program runs (or the link is busy). */
  globals(offset: number, size: number): Promise<Uint8Array | null>;
  /** Length and first items of the running program's lists, by their handles; an entry is null when the brick has no such list. null = link busy. */
  lists(handles: number[]): Promise<(BrickList | null)[] | null>;
  /** The screen as 178 x 128 bytes (1 = dark); null = this brick does not give it out. */
  screen(): Promise<Uint8Array | null>;
  /** Switches the sensor on port 1..4 to `mode` (this changes what a running program reads); its value there. */
  sensorMode(port: number, mode: number): Promise<number>;
  files(path: string): Promise<BrickFile[]>;
  fileRead(path: string): Promise<Uint8Array>;
  fileDelete(path: string): Promise<void>;
  /** Starts a program that is on the brick. */
  runPath(path: string): Promise<void>;
}

export interface Platform {
  readonly desktop: boolean;
  openFile(): Promise<OpenedFile | null>;
  saveText(
    name: string,
    path: string | null,
    text: string,
    sidecar: string | null,
    saveAs: boolean,
  ): Promise<{ name: string; path: string | null } | null>;
  saveBinary(name: string, bytes: Uint8Array, ext: 'ev3' | 'rbf'): Promise<string | null>;
  saveToSdFolder(project: string, program: string, rbf: Uint8Array): Promise<string | null>;
  pickFontFiles(): Promise<(Uint8Array | null)[] | null>;
  readonly brick: BrickApi | null;
}

/** File names of the real brick fonts (same order as ev3_vm::FONT_FILES). */
export const FONT_FILES = [
  'brick_font_2011_v1.3-regular.bmp',
  'brick_font_2011_v1.3-bold.bmp',
  'brick_font_LARGE.bmp',
  'small_font.bmp',
];
