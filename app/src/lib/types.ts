// Shared frontend types (contract: docs/STAGE_B_CONTRACTS.md). Keep in sync with the Rust serde
// types in crates/ev3-blocks and crates/ev3-wasm.

export type Lang = 'zh-Hant' | 'en';
export type EditorMode = 'blocks' | 'text' | 'split';

export type MotorPort = 'A' | 'B' | 'C' | 'D';
export type SensorPort = 1 | 2 | 3 | 4;
export type MotorDevice = 'none' | 'large' | 'medium';
export type SensorDevice = 'none' | 'touch' | 'color' | 'ultrasonic' | 'gyro' | 'infrared';

/** Devices on the brick ports. Index 0..3 = motors A..D / sensors 1..4 (same as Rust `Ports`). */
export interface Ports {
  motors: [MotorDevice, MotorDevice, MotorDevice, MotorDevice];
  sensors: [SensorDevice, SensorDevice, SensorDevice, SensorDevice];
}

export const MOTOR_PORTS: MotorPort[] = ['A', 'B', 'C', 'D'];
export const SENSOR_PORTS: SensorPort[] = [1, 2, 3, 4];

export function defaultPorts(): Ports {
  return { motors: ['none', 'none', 'none', 'none'], sensors: ['none', 'none', 'none', 'none'] };
}

export interface Pos {
  x: number;
  y: number;
}

/** Positions of top-level block stacks: keys "vars", "main", "thread:<n>", "def:<name>". */
export interface Layout {
  stacks: Record<string, Pos>;
  /** keys of the stacks shown collapsed to one line (absent = none) */
  collapsed?: string[];
}

/** Sidecar file `<name>.ev3s.layout.json`. */
export interface Sidecar {
  version: 1;
  ports?: Ports;
  layout?: Layout;
}

/** Output of ev3_blocks::program_to_blocks (Blockly JSON serialization + program data). */
export interface BlocksDoc {
  name: string;
  trailing_comments: string[];
  workspace: unknown;
}

/** A problem shown in the UI (text underline, block badge, diagnostics list). */
export interface Diag {
  severity: 'error' | 'warning';
  key: string;
  /** Message in the current language (without location). */
  message: string;
  /** 1-based line/column; 0 when there is no text location. */
  line: number;
  col: number;
  /** Byte offsets into the text (UTF-8!). The text editor converts them to JS string offsets. */
  start: number;
  end: number;
  /** IR node id (pre-order) the problem belongs to, if known. */
  node?: number;
  /** Blockly block id, if known (filled by the app from the id map). */
  blockId?: string;
}
