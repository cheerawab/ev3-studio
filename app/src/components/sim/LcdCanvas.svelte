<script lang="ts">
  // The EV3 screen: VM framebuffer drawn with crisp integer nearest-neighbour scaling. The canvas
  // has 178k x 128k device pixels (k integer) and is shown at k / devicePixelRatio CSS px per LCD
  // pixel, so every LCD pixel is exactly k x k device pixels. Redraws only when sim.lcdVersion
  // changes (the brick pushes at most 10 frames/s).
  import { app } from '../../lib/state.svelte';
  import { t } from '../../lib/i18n';
  import { sim } from '../../lib/sim/controller.svelte';
  import { LCD_H, LCD_W, lcdScale, lcdToRgba } from '../../lib/sim/lcd';
  import ScreenOverlay from './ScreenOverlay.svelte';
  import { screenEdit } from '../../lib/screenEdit.svelte';

  let canvas = $state<HTMLCanvasElement>();
  let avail = $state(0);
  let dpr = $state(typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1);

  const scale = $derived(lcdScale(avail, dpr, app.settings.lcdScale));
  const tr = (k: string) => t(k, undefined, app.lang);

  $effect(() => {
    const f = () => (dpr = window.devicePixelRatio || 1);
    window.addEventListener('resize', f);
    return () => window.removeEventListener('resize', f);
  });

  let img: ImageData | null = null;
  $effect(() => {
    void sim.lcdVersion;
    const k = scale.k;
    const c = canvas;
    if (!c) return;
    const ctx = c.getContext('2d');
    if (!ctx) return;
    // set the size here too: the template may update width/height after this effect ran, which
    // clears the canvas and left a blank (transparent) LCD until the next VM push
    if (c.width !== LCD_W * k) c.width = LCD_W * k;
    if (c.height !== LCD_H * k) c.height = LCD_H * k;
    if (!img || img.width !== LCD_W * k || img.height !== LCD_H * k) img = ctx.createImageData(LCD_W * k, LCD_H * k);
    lcdToRgba(sim.lcd, k, img.data);
    ctx.putImageData(img, 0, 0);
  });
</script>

<div class="lcdwrap" bind:clientWidth={avail}>
  <div class="glass" style:width="{scale.cssW}px" style:height="{scale.cssH}px">
    <canvas
      bind:this={canvas}
      data-testid="lcd"
      width={LCD_W * scale.k}
      height={LCD_H * scale.k}
      style:width="{scale.cssW}px"
      style:height="{scale.cssH}px"
      aria-label={tr('sim.lcd')}
    ></canvas>
    {#if sim.status === 'idle' && !(screenEdit.shape && app.mode !== 'text')}
      <div class="hint">{tr('sim.idleHint')}</div>
    {/if}
    <ScreenOverlay />
  </div>
</div>

<style>
  .lcdwrap {
    width: 100%;
    display: flex;
    justify-content: center;
  }
  .glass {
    position: relative;
    flex: none;
    background: rgb(180, 192, 171); /* LCD_BG, also shown before the first draw */
  }
  canvas {
    display: block;
    image-rendering: pixelated;
    image-rendering: crisp-edges;
  }
  .hint {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0 12%;
    text-align: center;
    font-size: 13px;
    line-height: 1.4;
    color: #33413a;
    pointer-events: none;
  }
</style>
