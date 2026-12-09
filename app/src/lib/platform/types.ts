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
}

export interface BrickApi {
  scan(): Promise<BrickInfo[]>;
  connect(b: BrickInfo): Promise<{ name: string; firmware: string; battery: number }>;
  disconnect(): Promise<void>;
  status(): Promise<{ connected: boolean; name?: string }>;
  /** Uploads to ../prjs/<project>/<program>.rbf and optionally starts it. Returns the brick path. */
  downloadAndRun(project: string, program: string, rbf: Uint8Array, run: boolean): Promise<string>;
  stop(): Promise<void>;
  /** The ports and the battery; null while the link is busy (a download). Throws when the link is gone. */
  ports(): Promise<BrickPorts | null>;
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
