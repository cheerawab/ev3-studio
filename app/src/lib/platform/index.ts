// Picks the platform implementation: Tauri (desktop) or the browser.
import type { Platform } from './types';
import { browserPlatform } from './browser';

export const isDesktop = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

let impl: Platform = browserPlatform;

/** Loads the desktop implementation when running inside Tauri. Call once at start. */
export async function initPlatform(): Promise<Platform> {
  if (isDesktop) {
    const m = await import('./tauri');
    impl = m.tauriPlatform;
  }
  return impl;
}

/** The active platform (browser until initPlatform() resolved inside Tauri). */
export const platform: Platform = new Proxy({} as Platform, {
  get(_t, key) {
    return (impl as unknown as Record<string | symbol, unknown>)[key];
  },
});
