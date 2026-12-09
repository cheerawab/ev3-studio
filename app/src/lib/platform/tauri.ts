// Desktop platform: Tauri commands of app/src-tauri (native dialogs, files, SD-card folder, brick
// fonts, brick connection). Errors `{code, detail}` become translated messages.
import { invoke } from '@tauri-apps/api/core';
import type { BrickApi, BrickFile, BrickList, BrickInfo, BrickPorts, BrickSystemInfo, OpenedFile, Platform } from './types';
import { t } from '../i18n';
import { brickState } from './brickState.svelte';

interface CmdError {
  code: string;
  detail: string;
}

/** Turns a command error into an Error with a translated message. */
export function cmdError(e: unknown): Error {
  if (e && typeof e === 'object' && 'code' in e) {
    const c = e as CmdError;
    const key = `desktop.err.${c.code}`;
    const msg = t(key, { detail: c.detail ?? '' });
    return new Error(msg === key ? t('desktop.err.unknown', { detail: `${c.code}: ${c.detail}` }) : msg);
  }
  return e instanceof Error ? e : new Error(String(e));
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw cmdError(e);
  }
}

const bytes = (u: Uint8Array) => Array.from(u);

const brick: BrickApi = {
  async scan(): Promise<BrickInfo[]> {
    const r = await call<{ bricks: BrickInfo[]; warnings: CmdError[] }>('brick_scan');
    brickState.warnings = r.warnings.map((w) => cmdError(w).message);
    return r.bricks;
  },
  async connect(b: BrickInfo) {
    const r = await call<{ name: string; firmware: string; battery: number; kind: string; id: string }>('brick_connect', { kind: b.kind, id: b.id });
    brickState.connected = true;
    brickState.name = r.name;
    brickState.firmware = r.firmware;
    brickState.battery = r.battery;
    return { name: r.name, firmware: r.firmware, battery: r.battery };
  },
  async disconnect() {
    await call('brick_disconnect');
    brickState.connected = false;
    brickState.name = '';
  },
  async status() {
    const s = await call<{ connected: boolean; name?: string }>('brick_status');
    brickState.connected = s.connected;
    brickState.name = s.name ?? '';
    return s;
  },
  async downloadAndRun(project, program, rbf, run) {
    return call<string>('brick_download_and_run', { project, program, rbf: bytes(rbf), run });
  },
  async stop() {
    await call('brick_stop');
  },
  async ports() {
    try {
      return await invoke<BrickPorts>('brick_ports');
    } catch (e) {
      const code = e && typeof e === 'object' && 'code' in e ? (e as CmdError).code : '';
      if (code === 'busy') return null;
      if (code === 'link_lost' || code === 'not_connected') {
        brickState.connected = false;
        brickState.name = '';
      }
      throw cmdError(e);
    }
  },
  info: () => call<BrickSystemInfo>('brick_info'),
  async globals(offset, size) {
    try {
      const r = await invoke<number[] | null>('brick_globals', { offset, size });
      return r ? new Uint8Array(r) : null;
    } catch (e) {
      if (e && typeof e === 'object' && 'code' in e && (e as CmdError).code === 'busy') return null;
      throw cmdError(e);
    }
  },
  async lists(handles) {
    try {
      return await invoke<(BrickList | null)[]>('brick_lists', { handles });
    } catch (e) {
      if (e && typeof e === 'object' && 'code' in e && (e as CmdError).code === 'busy') return null;
      throw cmdError(e);
    }
  },
  async screen() {
    try {
      const r = await invoke<number[] | null>('brick_screen');
      return r ? new Uint8Array(r) : null;
    } catch (e) {
      if (e && typeof e === 'object' && 'code' in e && (e as CmdError).code === 'busy') return null;
      throw cmdError(e);
    }
  },
  sensorMode: (port, mode) => call<number>('brick_sensor_mode', { port, mode }),
  files: (path) => call<BrickFile[]>('brick_files', { path }),
  async fileRead(path) {
    return new Uint8Array(await call<number[]>('brick_file_read', { path }));
  },
  async fileDelete(path) {
    await call('brick_file_delete', { path });
  },
  async runPath(path) {
    await call('brick_run_path', { path });
  },
};

export const tauriPlatform: Platform = {
  desktop: true,
  brick,

  async openFile(): Promise<OpenedFile | null> {
    const r = await call<{ name: string; path: string; bytes: number[]; sidecar: string | null } | null>('open_file', {
      ui: { title: t('desktop.title_open'), filter: t('desktop.filter_ev3s') },
    });
    if (!r) return null;
    return { name: r.name, path: r.path, bytes: new Uint8Array(r.bytes), sidecar: r.sidecar };
  },

  async saveText(name, path, text, sidecar, saveAs) {
    return call<{ name: string; path: string } | null>('save_text', {
      path,
      name,
      text,
      sidecar,
      saveAs,
      ui: { title: t('desktop.title_save'), filter: t('desktop.filter_ev3s_save') },
    });
  },

  async saveBinary(name, data, ext) {
    return call<string | null>('save_binary', {
      name,
      bytes: bytes(data),
      ext,
      ui: { title: t(ext === 'ev3' ? 'desktop.title_export' : 'desktop.title_rbf'), filter: t(ext === 'ev3' ? 'desktop.filter_ev3' : 'desktop.filter_rbf') },
    });
  },

  async saveToSdFolder(project, program, rbf) {
    return call<string | null>('save_sd_folder', { project, program, rbf: bytes(rbf), ui: { title: t('desktop.title_sd') } });
  },

  async pickFontFiles() {
    const r = await call<(number[] | null)[] | null>('pick_font_files', { ui: { title: t('desktop.title_fonts'), filter: t('desktop.filter_bmp') } });
    return r ? r.map((x) => (x ? new Uint8Array(x) : null)) : null;
  },
};
