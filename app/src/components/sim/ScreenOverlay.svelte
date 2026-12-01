<script lang="ts">
  // Drag the selected Display block's shape on the simulated LCD: the coordinates go straight back
  // into the block (number inputs only; inputs holding an expression stay locked).
  import { app } from '../../lib/state.svelte';
  import { t } from '../../lib/i18n';
  import { screenEdit, setScreenValues, lcdClamp, FONT_CELL } from '../../lib/screenEdit.svelte';
  import { LCD_H, LCD_W } from '../../lib/sim/lcd';

  const tr = (k: string, a?: Record<string, string | number>) => (app.lang, t(k, a));
  let svg = $state<SVGSVGElement>();

  const shape = $derived(app.mode === 'text' ? null : screenEdit.shape);
  const n = (k: string, d = 0) => shape?.v[k] ?? d;
  const locked = (...ks: string[]) => ks.some((k) => shape?.v[k] === null || shape?.v[k] === undefined);

  // text box
  const cell = $derived(FONT_CELL[shape?.font ?? 0] ?? FONT_CELL[0]);
  const textW = $derived(Math.max(1, (shape?.text.length ?? 1)) * cell[0]);

  function toLcd(e: PointerEvent): [number, number] {
    const r = svg!.getBoundingClientRect();
    return [((e.clientX - r.left) / r.width) * LCD_W, ((e.clientY - r.top) / r.height) * LCD_H];
  }

  type Mode = 'move' | 'p1' | 'p2' | 'size' | 'radius';
  let drag: { mode: Mode; start: [number, number]; orig: Record<string, number> } | null = null;

  function down(e: PointerEvent, mode: Mode) {
    if (!shape) return;
    const need: Record<Mode, string[]> = {
      move: shape.kind === 'line' ? ['X1', 'Y1', 'X2', 'Y2'] : ['X', 'Y'],
      p1: ['X1', 'Y1'],
      p2: ['X2', 'Y2'],
      size: ['W', 'H'],
      radius: ['R'],
    };
    if (locked(...need[mode])) return;
    e.preventDefault();
    e.stopPropagation();
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    const orig: Record<string, number> = {};
    for (const [k, v] of Object.entries(shape.v)) if (v !== null) orig[k] = v;
    drag = { mode, start: toLcd(e), orig };
    setScreenValues({}, 'start');
  }

  function move(e: PointerEvent) {
    if (!drag || !shape) return;
    const [x, y] = toLcd(e);
    const dx = x - drag.start[0];
    const dy = y - drag.start[1];
    const o = drag.orig;
    const X = LCD_W - 1;
    const Y = LCD_H - 1;
    let vals: Record<string, number> = {};
    switch (drag.mode) {
      case 'move':
        if (shape.kind === 'line') {
          // keep the line's length: clamp the offset so both ends stay on the screen
          const ddx = Math.max(-Math.min(o.X1, o.X2), Math.min(X - Math.max(o.X1, o.X2), Math.round(dx)));
          const ddy = Math.max(-Math.min(o.Y1, o.Y2), Math.min(Y - Math.max(o.Y1, o.Y2), Math.round(dy)));
          vals = { X1: o.X1 + ddx, Y1: o.Y1 + ddy, X2: o.X2 + ddx, Y2: o.Y2 + ddy };
        } else {
          vals = { X: lcdClamp(o.X + dx, X), Y: lcdClamp(o.Y + dy, Y) };
        }
        break;
      case 'p1':
        vals = { X1: lcdClamp(x, X), Y1: lcdClamp(y, Y) };
        break;
      case 'p2':
        vals = { X2: lcdClamp(x, X), Y2: lcdClamp(y, Y) };
        break;
      case 'size':
        vals = { W: Math.max(1, lcdClamp(x - o.X, LCD_W)), H: Math.max(1, lcdClamp(y - o.Y, LCD_H)) };
        break;
      case 'radius':
        vals = { R: Math.max(1, Math.round(Math.hypot(x - o.X, y - o.Y))) };
        break;
    }
    setScreenValues(vals, 'move');
  }

  function up() {
    if (!drag) return;
    drag = null;
    setScreenValues({}, 'end');
  }

  const label = $derived.by(() => {
    if (!shape) return '';
    const s = shape;
    const f = (k: string) => (s.v[k] === null ? '?' : String(s.v[k]));
    switch (s.kind) {
      case 'line':
        return `(${f('X1')}, ${f('Y1')}) - (${f('X2')}, ${f('Y2')})`;
      case 'rect':
        return `(${f('X')}, ${f('Y')})  ${f('W')} × ${f('H')}`;
      case 'circle':
        return `(${f('X')}, ${f('Y')})  r ${f('R')}`;
      default:
        return `(${f('X')}, ${f('Y')})`;
    }
  });
</script>

{#if shape}
  <svg
    bind:this={svg}
    class="overlay"
    viewBox="0 0 {LCD_W} {LCD_H}"
    preserveAspectRatio="none"
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    role="application"
    aria-label={tr('sim.screen_edit')}
  >
    {#if shape.kind === 'text'}
      <rect role="presentation" class="body" class:locked={locked('X', 'Y')} x={n('X')} y={n('Y')} width={textW} height={cell[1]} onpointerdown={(e) => down(e, 'move')} />
    {:else if shape.kind === 'pixel'}
      <rect role="presentation" class="body" class:locked={locked('X', 'Y')} x={n('X') - 2} y={n('Y') - 2} width="5" height="5" onpointerdown={(e) => down(e, 'move')} />
    {:else if shape.kind === 'rect'}
      <rect role="presentation" class="body" class:locked={locked('X', 'Y')} x={n('X')} y={n('Y')} width={Math.max(1, n('W'))} height={Math.max(1, n('H'))} onpointerdown={(e) => down(e, 'move')} />
      <rect role="presentation" class="handle" class:locked={locked('W', 'H')} x={n('X') + n('W') - 2.5} y={n('Y') + n('H') - 2.5} width="5" height="5" onpointerdown={(e) => down(e, 'size')} />
    {:else if shape.kind === 'circle'}
      <circle role="presentation" class="body" class:locked={locked('X', 'Y')} cx={n('X')} cy={n('Y')} r={Math.max(1, n('R'))} onpointerdown={(e) => down(e, 'move')} />
      <rect role="presentation" class="handle" class:locked={locked('R')} x={n('X') + n('R') - 2.5} y={n('Y') - 2.5} width="5" height="5" onpointerdown={(e) => down(e, 'radius')} />
    {:else if shape.kind === 'line'}
      <line role="presentation" class="hit" x1={n('X1')} y1={n('Y1')} x2={n('X2')} y2={n('Y2')} onpointerdown={(e) => down(e, 'move')} />
      <line class="body line" x1={n('X1')} y1={n('Y1')} x2={n('X2')} y2={n('Y2')} />
      <rect role="presentation" class="handle" class:locked={locked('X1', 'Y1')} x={n('X1') - 2.5} y={n('Y1') - 2.5} width="5" height="5" onpointerdown={(e) => down(e, 'p1')} />
      <rect role="presentation" class="handle" class:locked={locked('X2', 'Y2')} x={n('X2') - 2.5} y={n('Y2') - 2.5} width="5" height="5" onpointerdown={(e) => down(e, 'p2')} />
    {/if}
  </svg>
  <div class="coords">{label}{#if Object.values(shape.v).some((v) => v === null)} · {tr('sim.screen_locked')}{/if}</div>
{/if}

<style>
  .overlay {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
    touch-action: none;
  }
  .body {
    fill: rgba(47, 111, 222, 0.18);
    stroke: #2f6fde;
    stroke-width: 1;
    stroke-dasharray: 3 2;
    vector-effect: non-scaling-stroke;
    cursor: move;
  }
  .body.line {
    fill: none;
    stroke-width: 2;
    pointer-events: none;
  }
  .hit {
    stroke: transparent;
    stroke-width: 7;
    cursor: move;
  }
  .handle {
    fill: #ff9f1a;
    stroke: #1f2933;
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
    cursor: crosshair;
  }
  .locked {
    cursor: not-allowed;
    stroke: #8d99a8;
  }
  .handle.locked {
    fill: #c3cad3;
  }
  .coords {
    position: absolute;
    right: 3px;
    bottom: 3px;
    padding: 1px 6px;
    border-radius: 4px;
    background: rgba(31, 41, 51, 0.78);
    font-size: 11px;
    color: #fff;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    pointer-events: none;
  }
</style>
