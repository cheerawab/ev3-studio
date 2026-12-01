// Copies Blockly's media (sprites, sounds, cursors) into public/blockly-media so the app never
// loads them from the network. Run by `npm run dev:web` / `npm run build`.
import { cpSync, existsSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const src = join(root, 'node_modules', 'blockly', 'media');
const dst = join(root, 'public', 'blockly-media');
if (!existsSync(src)) {
  console.error('blockly media not found; run npm install');
  process.exit(1);
}
mkdirSync(dst, { recursive: true });
cpSync(src, dst, { recursive: true });
