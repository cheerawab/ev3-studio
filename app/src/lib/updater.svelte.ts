// Updates of the desktop app from the GitHub releases (tauri-plugin-updater).
// - installed app (Windows installer, macOS .app): download, install, restart;
// - Windows portable zip (`update_mode` = "manual"): open the release page to download the new zip.
import { app } from './state.svelte';
import { t } from './i18n';
import { askConfirm as ask, showMessage as message } from './dialog';

export const RELEASES_URL = 'https://github.com/cheerawab/ev3-studio/releases/latest';

export const updateState = $state({
  /** current app version (desktop) */
  version: '',
  checking: false,
  /** progress 0..1 while downloading, null otherwise */
  progress: null as number | null,
});

let started = false;

/** Called once at startup (desktop): show the version and quietly look for an update. */
export async function initUpdater(): Promise<void> {
  if (started) return;
  started = true;
  try {
    const { getVersion } = await import('@tauri-apps/api/app');
    updateState.version = await getVersion();
  } catch {
    /* not in the desktop app */
  }
  if (import.meta.env.DEV) return; // `tauri dev`: no update checks
  setTimeout(() => void checkForUpdate(false), 4000);
}

/** Looks for a newer release. `manual` = the user asked (also report "up to date" and errors). */
export async function checkForUpdate(manual: boolean): Promise<void> {
  if (updateState.checking) return;
  updateState.checking = true;
  try {
    const { check } = await import('@tauri-apps/plugin-updater');
    const upd = await check();
    if (!upd) {
      if (manual) await message(t('upd.latest', { version: updateState.version }));
      return;
    }
    const notes = upd.body?.trim() ? `\n\n${upd.body.trim()}` : '';
    const { invoke } = await import('@tauri-apps/api/core');
    const mode = await invoke<string>('update_mode').catch(() => 'self');
    if (mode === 'manual') {
      if (await ask(t('upd.found_portable', { version: upd.version, current: updateState.version }) + notes)) {
        const { openUrl } = await import('@tauri-apps/plugin-opener');
        await openUrl(RELEASES_URL);
      }
      return;
    }
    if (!(await ask(t('upd.found', { version: upd.version, current: updateState.version }) + notes))) return;
    let total = 0;
    let got = 0;
    updateState.progress = 0;
    await upd.downloadAndInstall((e) => {
      if (e.event === 'Started') total = e.data.contentLength ?? 0;
      else if (e.event === 'Progress') {
        got += e.data.chunkLength;
        updateState.progress = total ? got / total : null;
        app.status = t('upd.downloading', { pct: total ? Math.round((got / total) * 100) : '…' });
      }
    });
    app.status = t('upd.restarting');
    const { relaunch } = await import('@tauri-apps/plugin-process');
    await relaunch();
  } catch (e) {
    if (manual) await message(t('upd.failed', { detail: e instanceof Error ? e.message : String(e) }));
    else console.warn('update check failed', e);
  } finally {
    updateState.checking = false;
    updateState.progress = null;
  }
}
