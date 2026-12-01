import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// Dev server port 5178 (CLAUDE.md). The same build runs in a plain browser and inside Tauri.
export default defineConfig({
  plugins: [svelte()],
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
