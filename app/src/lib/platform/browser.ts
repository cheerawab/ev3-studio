// Browser platform: file input / downloads, File System Access API where the browser has it
// (Chrome/Edge: save in place, SD-card folder). Brick connection: webBrick.ts.
import { mockBrick } from './mockBrick';
import { webBrick } from './webBrick';
import type { OpenedFile, Platform } from './types';
import { FONT_FILES } from './types';

type FsHandle = { getFile(): Promise<File>; createWritable(): Promise<{ write(d: BlobPart): Promise<void>; close(): Promise<void> }>; name: string };
type DirHandle = {
  name: string;
  getDirectoryHandle(n: string, o?: { create?: boolean }): Promise<DirHandle>;
  getFileHandle(n: string, o?: { create?: boolean }): Promise<FsHandle>;
};
type W = Window & {
  showSaveFilePicker?: (o: unknown) => Promise<FsHandle>;
  showDirectoryPicker?: (o?: unknown) => Promise<DirHandle>;
};

const LAYOUT_KEY = 'ev3studio.layout:';

function pickFiles(accept: string, multiple: boolean): Promise<File[] | null> {
  return new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = accept;
    input.multiple = multiple;
    input.style.display = 'none';
    document.body.appendChild(input);
    let done = false;
    const finish = (v: File[] | null) => {
      if (done) return;
      done = true;
      input.remove();
      resolve(v);
    };
    input.addEventListener('change', () => finish(input.files && input.files.length ? [...input.files] : null));
    input.addEventListener('cancel', () => finish(null));
    input.click();
  });
}

function download(name: string, data: BlobPart, type: string): void {
  const url = URL.createObjectURL(new Blob([data], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

async function bytesOf(f: File): Promise<Uint8Array> {
  return new Uint8Array(await f.arrayBuffer());
}

/** Handles of files saved in this session (Ctrl+S writes in place). */
const handles = new Map<string, FsHandle>();

/** The brick over WebHID / Web Serial; on the development page `?mockbrick` gives a pretend one. */
function findBrick(): Platform['brick'] {
  if (typeof location === 'undefined') return null;
  if (import.meta.env?.DEV && new URLSearchParams(location.search).has('mockbrick')) return mockBrick();
  return webBrick(navigator as Parameters<typeof webBrick>[0]);
}

export const browserPlatform: Platform = {
  desktop: false,
  brick: findBrick(),

  async openFile(): Promise<OpenedFile | null> {
    const files = await pickFiles('.ev3s,.ev3,.json,.txt', true);
    if (!files) return null;
    const main = files.find((f) => /\.(ev3s|ev3|txt)$/i.test(f.name)) ?? files[0];
    const side = files.find((f) => f !== main && /\.layout\.json$/i.test(f.name));
    let sidecar: string | null = side ? await side.text() : null;
    if (!sidecar) sidecar = localStorage.getItem(LAYOUT_KEY + main.name);
    return { name: main.name, path: null, bytes: await bytesOf(main), sidecar };
  },

  async saveText(name, _path, text, sidecar, saveAs) {
    const w = window as W;
    let finalName = name;
    if (w.showSaveFilePicker) {
      try {
        let h = saveAs ? undefined : handles.get(name);
        if (!h) {
          h = await w.showSaveFilePicker({
            suggestedName: name,
            types: [{ description: 'EV3 Studio', accept: { 'text/plain': ['.ev3s'] } }],
          });
        }
        const ws = await h.createWritable();
        await ws.write(text);
        await ws.close();
        finalName = h.name;
        handles.set(finalName, h);
      } catch (e) {
        if ((e as Error).name === 'AbortError') return null;
        throw e;
      }
    } else {
      download(name, text, 'text/plain;charset=utf-8');
    }
    // The browser cannot write a second file next to the first one without asking again;
    // keep the block layout in local storage under the file name instead.
    if (sidecar) localStorage.setItem(LAYOUT_KEY + finalName, sidecar);
    return { name: finalName, path: null };
  },

  async saveBinary(name, bytes, ext) {
    const w = window as W;
    if (w.showSaveFilePicker) {
      try {
        const h = await w.showSaveFilePicker({
          suggestedName: name,
          types: [{ description: ext === 'ev3' ? 'EV3 Lab project' : 'EV3 program', accept: { 'application/octet-stream': [`.${ext}`] } }],
        });
        const ws = await h.createWritable();
        await ws.write(bytes as BlobPart);
        await ws.close();
        return h.name;
      } catch (e) {
        if ((e as Error).name === 'AbortError') return null;
        throw e;
      }
    }
    download(name, bytes as BlobPart, 'application/octet-stream');
    return name;
  },

  async saveToSdFolder(project, program, rbf) {
    const w = window as W;
    if (!w.showDirectoryPicker) {
      // No folder access in this browser: download, the user copies it into <card>/<project>/.
      download(`${program}.rbf`, rbf as BlobPart, 'application/octet-stream');
      return `${project}/${program}.rbf (download)`;
    }
    try {
      const dir = await w.showDirectoryPicker({ mode: 'readwrite' });
      const sub = await dir.getDirectoryHandle(project, { create: true });
      const fh = await sub.getFileHandle(`${program}.rbf`, { create: true });
      const ws = await fh.createWritable();
      await ws.write(rbf as BlobPart);
      await ws.close();
      return `${dir.name}/${project}/${program}.rbf`;
    } catch (e) {
      if ((e as Error).name === 'AbortError') return null;
      throw e;
    }
  },

  async pickFontFiles() {
    const files = await pickFiles('.bmp', true);
    if (!files) return null;
    const out: (Uint8Array | null)[] = [null, null, null, null];
    for (const f of files) {
      const i = FONT_FILES.findIndex((n) => n.toLowerCase() === f.name.toLowerCase());
      if (i >= 0) out[i] = await bytesOf(f);
    }
    return out;
  },
};
