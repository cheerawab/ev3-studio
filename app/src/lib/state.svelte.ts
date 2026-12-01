// Global app state (Svelte 5 runes). Owned by the app shell; other parts READ it and may write
// the fields documented as shared (ports). See docs/STAGE_B_CONTRACTS.md.
import type { Diag, EditorMode, Lang, Layout, Ports } from './types';
import { defaultPorts } from './types';

export interface Settings {
  /** User-supplied brick font BMPs (normal 8x9, bold 8x8, large 16x16, tiny 5x7); null = original font. */
  fontBmps: (Uint8Array | null)[];
  /** LCD scale factor in the simulator (integer, nearest neighbour). 0 = fit. */
  lcdScale: number;
  /** Play simulator tones with WebAudio. */
  sound: boolean;
  /** Font size of the text editor in px (changed by pinch / Ctrl(Cmd)+wheel over the text). */
  editorFontSize: number;
  /** App colour theme: follow the OS, or always light / dark. */
  theme: ThemeSetting;
}

export type ThemeSetting = 'system' | 'light' | 'dark';

export const app = $state({
  lang: 'zh-Hant' as Lang,
  mode: 'blocks' as EditorMode,
  /** Current program text (.ev3s). Canonical after block edits; raw while the user types. */
  source: '',
  /** Name shown in the title (file name without folders). */
  fileName: 'untitled.ev3s',
  /** Full path (desktop) or null (browser / never saved). */
  filePath: null as string | null,
  dirty: false,
  /** Diagnostics of the current source (check + compile). */
  diagnostics: [] as Diag[],
  /** SHARED: devices on the ports (port panel edits, blocks/simulator read). */
  ports: defaultPorts() as Ports,
  /** Block stack positions (sidecar). */
  layout: { stacks: {} } as Layout,
  settings: { fontBmps: [null, null, null, null], lcdScale: 0, sound: true, editorFontSize: 15, theme: 'system' } as Settings,
  /** Resolved theme (system setting applied). */
  dark: false,
  /** Status bar text. */
  status: '',
  /** True when running inside Tauri (desktop). */
  desktop: false,
});
