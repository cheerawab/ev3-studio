import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import type { Plugin } from 'vite';

// Dev: reload the whole page on every source change instead of hot module replacement. HMR
// re-created module state (doc.svelte.ts held the editors) while the mounted components kept the
// old instances, which left the app half-broken (empty text, "cannot switch to blocks"). The
// current program survives the reload through the autosave.
const fullReload = (): Plugin => ({
  name: 'ev3-full-reload',
  apply: 'serve',
  handleHotUpdate({ server }) {
    server.ws.send({ type: 'full-reload' });
    return [];
  },
});

// Dev server port 5178 (CLAUDE.md). The same build runs in a plain browser and inside Tauri.
export default defineConfig({
  plugins: [svelte({ compilerOptions: { hmr: false } }), fullReload()],
  clearScreen: false,
  server: { port: 5178, strictPort: true, host: 'localhost', fs: { allow: ['..'] } },
  preview: { port: 5178, strictPort: true },
  envPrefix: ['VITE_', 'TAURI_'],
  build: { target: 'es2022', sourcemap: false, chunkSizeWarningLimit: 4000 },
  test: {
    environment: 'node',
    include: ['tests/**/*.test.ts'],
  },
});
