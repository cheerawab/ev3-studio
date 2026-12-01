// Loads the WASM core synchronously for Node tests (build it first: npm run wasm).
// Paths are relative to the app folder (vitest runs there), so this also works under jsdom.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { initCoreSync } from '../src/lib/core';

const APP = process.cwd();

export function loadCore(): void {
  initCoreSync(readFileSync(resolve(APP, 'src/wasm/pkg/ev3_wasm_bg.wasm')));
}

export function example(name: string): string {
  return readFileSync(resolve(APP, '../examples', `${name}.ev3s`), 'utf8');
}
