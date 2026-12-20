<script lang="ts">
  // The drawing pad: draw a black and white picture (up to the 178 x 128 screen), save it in the
  // program (lib/images.ts) and draw it with the "draw picture" block / screen.image.
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { pad } from '../lib/pad.svelte';
  import { MAX_W, MAX_H, listImages, pixelsOf, encodePixels, nameIsValid, putImage, removeImage } from '../lib/images';
  import { ui } from '../lib/actions.svelte';
  import { askConfirm } from '../lib/dialog';
  import Pencil from '@lucide/svelte/icons/pencil';
  import Eraser from '@lucide/svelte/icons/eraser';
  import Minus from '@lucide/svelte/icons/minus';
  import Square from '@lucide/svelte/icons/square';
  import Circle from '@lucide/svelte/icons/circle';
  import PaintBucket from '@lucide/svelte/icons/paint-bucket';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import ImageUp from '@lucide/svelte/icons/image-up';
  import Grid3x3 from '@lucide/svelte/icons/grid-3x3';
  import X from '@lucide/svelte/icons/x';

  const tr = (k: string, a?: Record<string, string | number>) => (app.lang, t(k, a));

  type Tool = 'pen' | 'eraser' | 'line' | 'rect' | 'rectFill' | 'circle' | 'circleFill' | 'bucket';
  interface Snap {
    w: number;
    h: number;
    px: Uint8Array;
  }

  let name = $state('');
  let isNew = $state(true);
  let w = $state(64);
  let h = $state(64);
  let px: Uint8Array = new Uint8Array(64 * 64);
  let tool = $state<Tool>('pen');
  let brush = $state(1);
  let grid = $state(true);
  let addUse = $state(true);
  let error = $state('');
  let canUndo = $state(false);
  let canRedo = $state(false);
  let canvas = $state<HTMLCanvasElement | null>(null);
  let fileInput = $state<HTMLInputElement | null>(null);
  const undoStack: Snap[] = [];
  const redoStack: Snap[] = [];
  let draft: Snap | null = null;
  let stroke: { start: [number, number]; last: [number, number]; value: 0 | 1 } | null = null;

  const pictures = $derived(pad.open ? listImages(app.source) : []);
  /** screen pixels per picture pixel */
  const scale = $derived(Math.max(2, Math.min(Math.floor(640 / w), Math.floor(480 / h), 14)));

  // load the picture named by the pad (or a blank one) when it opens
  let wasOpen = false;
  $effect(() => {
    if (pad.open && !wasOpen) load(pad.name);
    wasOpen = pad.open;
  });

  function load(picName: string) {
    error = '';
    undoStack.length = 0;
    redoStack.length = 0;
    canUndo = canRedo = false;
    const p = picName ? listImages(app.source).find((i) => i.name === picName) : undefined;
    if (p) {
      name = p.name;
      isNew = false;
      w = p.width;
      h = p.height;
      px = pixelsOf(p);
      addUse = false;
    } else {
      name = nextName();
      isNew = true;
      w = 64;
      h = 64;
      px = new Uint8Array(w * h);
      addUse = true;
    }
  }

  function nextName(): string {
    const used = new Set(listImages(app.source).map((i) => i.name));
    for (let n = 1; ; n++) if (!used.has(`pic${n}`)) return `pic${n}`;
  }

  // ------------------------------------------------------------------ drawing
  $effect(() => {
    // redraw when anything the picture looks like changes
    void [pad.open, w, h, scale, grid, canvas, revision];
    draw();
  });
  let revision = $state(0);

  function draw() {
    const c = canvas;
    if (!c || !pad.open) return;
    c.width = w * scale;
    c.height = h * scale;
    const g = c.getContext('2d')!;
    g.fillStyle = '#fff';
    g.fillRect(0, 0, c.width, c.height);
    g.fillStyle = '#111';
    for (let y = 0; y < h; y++) {
      let x = 0;
      while (x < w) {
        if (px[y * w + x]) {
          const s = x;
          while (x < w && px[y * w + x]) x++;
          g.fillRect(s * scale, y * scale, (x - s) * scale, scale);
        } else x++;
      }
    }
    if (grid && scale >= 6) {
      g.strokeStyle = 'rgba(80, 120, 200, 0.22)';
      g.lineWidth = 1;
      g.beginPath();
      for (let x = 1; x < w; x++) {
        g.moveTo(x * scale + 0.5, 0);
        g.lineTo(x * scale + 0.5, h * scale);
      }
      for (let y = 1; y < h; y++) {
        g.moveTo(0, y * scale + 0.5);
        g.lineTo(w * scale, y * scale + 0.5);
      }
      g.stroke();
    }
  }

  const redraw = () => revision++;

  function snapshot(): Snap {
    return { w, h, px: px.slice() };
  }

  function pushUndo(s: Snap = snapshot()) {
    undoStack.push(s);
    if (undoStack.length > 80) undoStack.shift();
    redoStack.length = 0;
    canUndo = true;
    canRedo = false;
  }

  function restore(s: Snap) {
    w = s.w;
    h = s.h;
    px = s.px.slice();
    redraw();
  }

  function undo() {
    const s = undoStack.pop();
    if (!s) return;
    redoStack.push(snapshot());
    restore(s);
    canUndo = undoStack.length > 0;
    canRedo = true;
  }

  function redo() {
    const s = redoStack.pop();
    if (!s) return;
    undoStack.push(snapshot());
    restore(s);
    canUndo = true;
    canRedo = redoStack.length > 0;
  }

  const inside = (x: number, y: number) => x >= 0 && y >= 0 && x < w && y < h;
  function set(x: number, y: number, v: 0 | 1) {
    if (inside(x, y)) px[y * w + x] = v;
  }

  function stamp(x: number, y: number, v: 0 | 1) {
    const o = Math.floor(brush / 2);
    for (let dy = 0; dy < brush; dy++) for (let dx = 0; dx < brush; dx++) set(x - o + dx, y - o + dy, v);
  }

  /** Bresenham line; `plot` is called for every pixel. */
  function walk(x0: number, y0: number, x1: number, y1: number, plot: (x: number, y: number) => void) {
    const dx = Math.abs(x1 - x0);
    const dy = -Math.abs(y1 - y0);
    const sx = x0 < x1 ? 1 : -1;
    const sy = y0 < y1 ? 1 : -1;
    let err = dx + dy;
    for (;;) {
      plot(x0, y0);
      if (x0 === x1 && y0 === y1) break;
      const e2 = 2 * err;
      if (e2 >= dy) {
        err += dy;
        x0 += sx;
      }
      if (e2 <= dx) {
        err += dx;
        y0 += sy;
      }
    }
  }

  function rect(x0: number, y0: number, x1: number, y1: number, filled: boolean, v: 0 | 1) {
    const [a, b] = [Math.min(x0, x1), Math.max(x0, x1)];
    const [c, d] = [Math.min(y0, y1), Math.max(y0, y1)];
    for (let y = c; y <= d; y++) {
      for (let x = a; x <= b; x++) {
        if (filled || x === a || x === b || y === c || y === d) {
          if (filled) set(x, y, v);
          else stamp(x, y, v);
        }
      }
    }
  }

  function circle(cx: number, cy: number, ex: number, ey: number, filled: boolean, v: 0 | 1) {
    const r = Math.round(Math.hypot(ex - cx, ey - cy));
    if (filled) {
      for (let y = -r; y <= r; y++) {
        const half = Math.floor(Math.sqrt(r * r - y * y) + 0.5);
        for (let x = -half; x <= half; x++) set(cx + x, cy + y, v);
      }
      return;
    }
    // midpoint circle
    let x = r;
    let y = 0;
    let err = 1 - r;
    while (x >= y) {
      for (const [px_, py_] of [[x, y], [y, x], [-y, x], [-x, y], [-x, -y], [-y, -x], [y, -x], [x, -y]]) stamp(cx + px_, cy + py_, v);
      y++;
      if (err < 0) err += 2 * y + 1;
      else {
        x--;
        err += 2 * (y - x) + 1;
      }
    }
  }

  function flood(x: number, y: number, v: 0 | 1) {
    if (!inside(x, y)) return;
    const from = px[y * w + x];
    if (from === v) return;
    const todo = [[x, y]];
    while (todo.length) {
      const [cx, cy] = todo.pop()!;
      if (!inside(cx, cy) || px[cy * w + cx] !== from) continue;
      px[cy * w + cx] = v;
      todo.push([cx + 1, cy], [cx - 1, cy], [cx, cy + 1], [cx, cy - 1]);
    }
  }

  function cell(e: PointerEvent): [number, number] {
    const r = canvas!.getBoundingClientRect();
    return [Math.floor(((e.clientX - r.left) / r.width) * w), Math.floor(((e.clientY - r.top) / r.height) * h)];
  }

  function down(e: PointerEvent) {
    if (e.button !== 0 && e.button !== 2) return;
    e.preventDefault();
    canvas!.setPointerCapture(e.pointerId);
    const [x, y] = cell(e);
    // the right button draws with the other colour
    let value: 0 | 1 = tool === 'eraser' ? 0 : 1;
    if (e.button === 2) value = value === 1 ? 0 : 1;
    pushUndo();
    if (tool === 'bucket') {
      flood(x, y, value);
      redraw();
      return;
    }
    stroke = { start: [x, y], last: [x, y], value };
    if (tool === 'pen' || tool === 'eraser') {
      stamp(x, y, value);
    } else {
      draft = snapshot();
    }
    redraw();
  }

  function move(e: PointerEvent) {
    if (!stroke) return;
    const [x, y] = cell(e);
    if (x === stroke.last[0] && y === stroke.last[1]) return;
    if (tool === 'pen' || tool === 'eraser') {
      walk(stroke.last[0], stroke.last[1], x, y, (a, b) => stamp(a, b, stroke!.value));
    } else if (draft) {
      px = draft.px.slice();
      shape(stroke.start, [x, y], stroke.value);
    }
    stroke.last = [x, y];
    redraw();
  }

  function shape(a: [number, number], b: [number, number], v: 0 | 1) {
    if (tool === 'line') walk(a[0], a[1], b[0], b[1], (x, y) => stamp(x, y, v));
    else if (tool === 'rect') rect(a[0], a[1], b[0], b[1], false, v);
    else if (tool === 'rectFill') rect(a[0], a[1], b[0], b[1], true, v);
    else if (tool === 'circle') circle(a[0], a[1], b[0], b[1], false, v);
    else if (tool === 'circleFill') circle(a[0], a[1], b[0], b[1], true, v);
  }

  function up() {
    stroke = null;
    draft = null;
  }

  // ------------------------------------------------------------------ whole picture
  function resize(nw: number, nh: number) {
    nw = Math.max(1, Math.min(MAX_W, Math.round(nw) || 1));
    nh = Math.max(1, Math.min(MAX_H, Math.round(nh) || 1));
    if (nw === w && nh === h) return;
    pushUndo();
    const next = new Uint8Array(nw * nh);
    for (let y = 0; y < Math.min(h, nh); y++) for (let x = 0; x < Math.min(w, nw); x++) next[y * nw + x] = px[y * w + x];
    w = nw;
    h = nh;
    px = next;
    redraw();
  }

  function clearAll() {
    pushUndo();
    px = new Uint8Array(w * h);
    redraw();
  }

  function invertAll() {
    pushUndo();
    px = px.map((v) => v ^ 1);
    redraw();
  }

  function flip(horizontal: boolean) {
    pushUndo();
    const next = new Uint8Array(w * h);
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) next[y * w + x] = horizontal ? px[y * w + (w - 1 - x)] : px[(h - 1 - y) * w + x];
    px = next;
    redraw();
  }

  async function importFile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    try {
      const bmp = await createImageBitmap(file);
      // as big as fits the screen, in the shape of the file (a picture that is already small stays)
      const k = Math.min(MAX_W / bmp.width, MAX_H / bmp.height, bmp.width <= MAX_W && bmp.height <= MAX_H ? 1 : Infinity);
      const nw = Math.max(1, Math.round(bmp.width * k));
      const nh = Math.max(1, Math.round(bmp.height * k));
      const c = document.createElement('canvas');
      c.width = nw;
      c.height = nh;
      const g = c.getContext('2d', { willReadFrequently: true })!;
      g.fillStyle = '#fff';
      g.fillRect(0, 0, nw, nh);
      g.drawImage(bmp, 0, 0, nw, nh);
      const data = g.getImageData(0, 0, nw, nh).data;
      pushUndo();
      w = nw;
      h = nh;
      px = new Uint8Array(nw * nh);
      for (let i = 0; i < nw * nh; i++) {
        const lum = 0.299 * data[4 * i] + 0.587 * data[4 * i + 1] + 0.114 * data[4 * i + 2];
        px[i] = lum < 128 ? 1 : 0;
      }
      error = '';
      redraw();
    } catch {
      error = tr('pad.import_fail');
    }
  }

  // ------------------------------------------------------------------ done
  function close() {
    pad.open = false;
  }

  function save() {
    const n = name.trim();
    if (!nameIsValid(n)) {
      error = tr('pad.bad_name');
      return;
    }
    if (isNew && listImages(app.source).some((p) => p.name === n)) {
      error = tr('pad.dup_name', { name: n });
      return;
    }
    putImage(
      { name: n, width: w, height: h, data: encodePixels(px) },
      isNew && addUse ? { x: Math.floor((MAX_W - w) / 2), y: Math.floor((MAX_H - h) / 2) } : undefined,
    );
    ui.toast = { text: tr('pad.saved', { name: n }), kind: 'ok' };
    close();
  }

  async function remove() {
    if (!(await askConfirm(tr('pad.confirm_delete', { name })))) return;
    removeImage(name);
    ui.toast = { text: tr('pad.deleted', { name }), kind: 'info' };
    close();
  }

  function keys(e: KeyboardEvent) {
    if (e.key === 'Escape') close();
    else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'z') {
      e.preventDefault();
      e.stopPropagation();
      if (e.shiftKey) redo();
      else undo();
    } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'y') {
      e.preventDefault();
      redo();
    }
  }

  const TOOLS: { id: Tool; label: string; icon: typeof Pencil }[] = [
    { id: 'pen', label: 'pad.pen', icon: Pencil },
    { id: 'eraser', label: 'pad.eraser', icon: Eraser },
    { id: 'line', label: 'pad.line', icon: Minus },
    { id: 'rect', label: 'pad.rect', icon: Square },
    { id: 'rectFill', label: 'pad.rect_fill', icon: Square },
    { id: 'circle', label: 'pad.circle', icon: Circle },
    { id: 'circleFill', label: 'pad.circle_fill', icon: Circle },
    { id: 'bucket', label: 'pad.bucket', icon: PaintBucket },
  ];
</script>

{#if pad.open}
  <div class="overlay" role="presentation" onkeydown={keys}>
    <div class="dialog" role="dialog" aria-modal="true" aria-label={tr('pad.title')} data-testid="pad" tabindex="-1">
      <header>
        <h2>{tr('pad.title')}</h2>
        <button class="x" onclick={close} aria-label={tr('pad.cancel')} title={tr('pad.cancel')}><X size={16} aria-hidden="true" /></button>
      </header>

      <div class="row">
        <label>
          {tr('pad.pick')}
          <select
            data-testid="pad-pick"
            value={isNew ? '' : name}
            onchange={(e) => {
              pad.name = e.currentTarget.value;
              load(pad.name);
            }}
          >
            <option value="">{tr('pad.new_pic')}</option>
            {#each pictures as p (p.name)}<option value={p.name}>{p.name} ({p.width}×{p.height})</option>{/each}
          </select>
        </label>
        <label>
          {tr('pad.name')}
          <input class="name" data-testid="pad-name" bind:value={name} disabled={!isNew} spellcheck="false" />
        </label>
        <label>
          {tr('pad.size')}
          <input class="num" type="number" min="1" max={MAX_W} value={w} onchange={(e) => resize(Number(e.currentTarget.value), h)} data-testid="pad-w" />
          ×
          <input class="num" type="number" min="1" max={MAX_H} value={h} onchange={(e) => resize(w, Number(e.currentTarget.value))} data-testid="pad-h" />
        </label>
        <button onclick={() => resize(MAX_W, MAX_H)} data-testid="pad-full">{tr('pad.full')}</button>
      </div>

      <div class="row tools" role="toolbar" aria-label={tr('pad.title')}>
        {#each TOOLS as tl (tl.id)}
          {@const Icon = tl.icon}
          <button class="tool" class:on={tool === tl.id} onclick={() => (tool = tl.id)} title={tr(tl.label)} aria-label={tr(tl.label)} aria-pressed={tool === tl.id} data-testid={`pad-tool-${tl.id}`}>
            <Icon size={16} aria-hidden="true" fill={tl.id.endsWith('Fill') ? 'currentColor' : 'none'} />
          </button>
        {/each}
        <label class="brush">
          {tr('pad.brush')}
          <input type="range" min="1" max="6" bind:value={brush} data-testid="pad-brush" />
          {brush}
        </label>
        <span class="gap"></span>
        <button onclick={undo} disabled={!canUndo} title={tr('pad.undo')} aria-label={tr('pad.undo')} data-testid="pad-undo"><Undo2 size={16} aria-hidden="true" /></button>
        <button onclick={redo} disabled={!canRedo} title={tr('pad.redo')} aria-label={tr('pad.redo')} data-testid="pad-redo"><Redo2 size={16} aria-hidden="true" /></button>
        <button class="tool" class:on={grid} onclick={() => (grid = !grid)} title={tr('pad.grid')} aria-label={tr('pad.grid')} aria-pressed={grid}><Grid3x3 size={16} aria-hidden="true" /></button>
      </div>

      <div class="stage">
        <canvas
          bind:this={canvas}
          class="canvas"
          data-testid="pad-canvas"
          onpointerdown={down}
          onpointermove={move}
          onpointerup={up}
          onpointercancel={up}
          oncontextmenu={(e) => e.preventDefault()}
        ></canvas>
      </div>

      <div class="row">
        <button onclick={clearAll} data-testid="pad-clear">{tr('pad.clear')}</button>
        <button onclick={invertAll}>{tr('pad.invert')}</button>
        <button onclick={() => flip(true)}>{tr('pad.flip_h')}</button>
        <button onclick={() => flip(false)}>{tr('pad.flip_v')}</button>
        <button onclick={() => fileInput?.click()}><ImageUp size={16} aria-hidden="true" />{tr('pad.import')}</button>
        <input bind:this={fileInput} type="file" accept="image/*" hidden onchange={importFile} />
      </div>

      <p class="muted">{tr('pad.hint')}</p>
      {#if error}<p class="error" role="alert" data-testid="pad-error">{error}</p>{/if}

      <footer>
        {#if isNew}
          <label class="use"><input type="checkbox" bind:checked={addUse} data-testid="pad-use" /> {tr('pad.add_use')}</label>
        {:else}
          <button class="danger" onclick={remove} data-testid="pad-delete">{tr('pad.delete')}</button>
        {/if}
        <span class="gap"></span>
        <button onclick={close} data-testid="pad-cancel">{tr('pad.cancel')}</button>
        <button class="primary" onclick={save} data-testid="pad-save">{tr('pad.save')}</button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .overlay { position: fixed; inset: 0; background: rgba(20, 28, 40, 0.45); display: grid; place-items: center; z-index: 120; }
  .dialog { background: var(--panel); color: var(--text); border-radius: 12px; padding: 14px 18px 16px; width: min(860px, 96vw); max-height: 96vh; overflow: auto; box-shadow: 0 12px 40px rgba(0,0,0,.25); outline: none; }
  header { display: flex; align-items: center; margin-bottom: 6px; }
  h2 { margin: 0; font-size: 20px; flex: 1; }
  .x { border: 0; background: none; cursor: pointer; padding: 4px; min-height: 0; display: inline-flex; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; margin: 8px 0; }
  label { display: inline-flex; align-items: center; gap: 6px; font-size: 14px; }
  button { border: 1px solid var(--border); border-radius: 8px; padding: 6px 12px; background: var(--panel-2); color: var(--text); cursor: pointer; font-size: 14px; min-height: 34px; display: inline-flex; align-items: center; gap: 6px; }
  button.primary { background: var(--accent); border-color: var(--accent); font-weight: 700; }
  button.danger { color: var(--error); }
  button.tool { padding: 6px 9px; }
  button.tool.on { background: var(--accent); border-color: var(--accent); }
  button:disabled { opacity: 0.45; cursor: default; }
  input, select { border: 1px solid var(--border); border-radius: 6px; padding: 5px 8px; font-size: 14px; background: var(--panel); color: var(--text); }
  input.name { width: 120px; }
  input.num { width: 64px; }
  .tools { padding: 6px 8px; border: 1px solid var(--border); border-radius: 10px; }
  .gap { flex: 1; }
  .brush input { padding: 0; }
  .stage { display: grid; place-items: center; padding: 10px; background: var(--panel-2); border-radius: 10px; overflow: auto; max-height: 56vh; }
  .canvas { image-rendering: pixelated; border: 1px solid var(--border); background: #fff; cursor: crosshair; touch-action: none; max-width: 100%; }
  .muted { color: var(--muted); font-size: 13px; margin: 6px 0; }
  .error { color: var(--error); font-size: 14px; margin: 6px 0; }
  footer { display: flex; align-items: center; gap: 8px; margin-top: 10px; }
  .use { cursor: pointer; }
</style>
