<script lang="ts">
  // A draggable dial = turning a shaft by hand (original drawing). Dragging turns the dial by the
  // pointer's angular movement around the centre (it never jumps to the pointer) and keeps counting
  // past full turns. Mouse and touch via pointer events (pointer capture, touch-action: none);
  // arrow keys turn it in 5° steps (Shift: 30°). `kind="gyro"` draws a robot seen from above.
  import { AngleUnwrapper, mod360, pointerAngle } from '../lib/sim/angle';

  interface Props {
    /** Current (unwrapped) angle in degrees; the needle shows it. */
    angle: number;
    /** Power -100..100 shown as an arc (motor only); null/undefined = no arc. */
    power?: number | null;
    kind?: 'motor' | 'gyro';
    size?: number;
    testid?: string;
    label: string;
    help?: string;
    ongrab?: () => void;
    onturn: (deg: number) => void;
    onrelease?: () => void;
  }
  let { angle, power = null, kind = 'motor', size = 92, testid, label, help, ongrab, onturn, onrelease }: Props = $props();

  let el = $state<SVGSVGElement>();
  let dragging = $state<number | null>(null);
  let unwrap: AngleUnwrapper | null = null;
  let cx = 0;
  let cy = 0;
  let dead = 0;

  const rot = $derived(mod360(angle));
  const pw = $derived(power === null || !Number.isFinite(power) ? 0 : Math.max(-100, Math.min(100, power)));

  function down(e: PointerEvent) {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    if (dragging !== null || !el) return;
    e.preventDefault();
    el.focus({ preventScroll: true });
    try {
      el.setPointerCapture(e.pointerId);
    } catch {
      /* synthetic events */
    }
    const r = el.getBoundingClientRect();
    cx = r.left + r.width / 2;
    cy = r.top + r.height / 2;
    dead = r.width * 0.08;
    dragging = e.pointerId;
    unwrap = new AngleUnwrapper(angle, pointerAngle(cx, cy, e.clientX, e.clientY));
    ongrab?.();
  }

  function move(e: PointerEvent) {
    if (e.pointerId !== dragging || !unwrap) return;
    if (Math.hypot(e.clientX - cx, e.clientY - cy) < dead) return;
    onturn(unwrap.update(pointerAngle(cx, cy, e.clientX, e.clientY)));
  }

  function up(e: PointerEvent) {
    if (e.pointerId !== dragging) return;
    dragging = null;
    unwrap = null;
    onrelease?.();
  }

  function key(e: KeyboardEvent) {
    const step = e.shiftKey ? 30 : 5;
    let d = 0;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') d = step;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') d = -step;
    else if (e.key === 'PageUp') d = 90;
    else if (e.key === 'PageDown') d = -90;
    if (!d) return;
    e.preventDefault();
    onturn(angle + d);
  }

  const ticks = Array.from({ length: 12 }, (_, i) => i * 30);
</script>

<svg
  bind:this={el}
  class="dial {kind}"
  class:dragging={dragging !== null}
  width={size}
  height={size}
  viewBox="-50 -50 100 100"
  role="slider"
  tabindex="0"
  aria-label={label}
  aria-valuenow={Math.round(angle)}
  aria-valuetext="{Math.round(angle)}°"
  data-testid={testid}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  onlostpointercapture={up}
  onkeydown={key}
  oncontextmenu={(e) => e.preventDefault()}
>
  {#if help}<title>{help}</title>{/if}
  {#if kind === 'motor'}
    <circle r="45" class="track" />
    {#if pw !== 0}
      <circle
        r="45"
        class="power"
        class:neg={pw < 0}
        pathLength="100"
        stroke-dasharray="{Math.abs(pw)} 100"
        transform={pw < 0 ? 'scale(-1,1) rotate(-90)' : 'rotate(-90)'}
      />
    {/if}
    {#each ticks as a (a)}
      <line y1="-41" y2={a % 90 === 0 ? -36 : -38.5} class="tick" transform="rotate({a})" />
    {/each}
    <g transform="rotate({rot})">
      <circle r="33" class="hub" />
      {#each [45, 135, 225, 315] as a (a)}
        <circle cx="0" cy="-20" r="4.2" class="hole" transform="rotate({a})" />
      {/each}
      <path d="M-2.6 -8 h5.2 v5.4 h5.4 v5.2 h-5.4 v5.4 h-5.2 v-5.4 h-5.4 v-5.2 h5.4 z" class="axle" />
      <path d="M0 -31 L4.5 -22 L-4.5 -22 Z" class="needle" />
    </g>
  {:else}
    <circle r="45" class="face" />
    {#each ticks as a (a)}
      <line y1="-45" y2={a % 90 === 0 ? -38 : -41.5} class="tick" transform="rotate({a})" />
    {/each}
    <text y="-27" class="lbl">0</text>
    <g transform="rotate({rot})">
      <rect x="-14" y="-17" width="28" height="34" rx="6" class="body" />
      <rect x="-19" y="-11" width="6" height="18" rx="2" class="wheel" />
      <rect x="13" y="-11" width="6" height="18" rx="2" class="wheel" />
      <path d="M0 -31 L7 -19 L-7 -19 Z" class="needle" />
      <circle r="4" class="eye" cy="-6" />
    </g>
  {/if}
</svg>

<style>
  .dial {
    display: block;
    flex: none;
    touch-action: none;
    cursor: grab;
    border-radius: 50%;
    outline: none;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
  }
  .dial.dragging {
    cursor: grabbing;
  }
  .dial:focus-visible {
    box-shadow: 0 0 0 3px var(--accent, #ff9f1a);
  }
  .track {
    fill: #f6f7f9;
    stroke: #dfe3e9;
    stroke-width: 6;
  }
  .power {
    fill: none;
    stroke: var(--ok, #2b9348);
    stroke-width: 6;
    stroke-linecap: butt;
  }
  .power.neg {
    stroke: #e8590c;
  }
  .tick {
    stroke: #a3abb5;
    stroke-width: 1.4;
  }
  .hub {
    fill: #fbfbfc;
    stroke: #9aa3ae;
    stroke-width: 1.6;
  }
  .dragging .hub {
    fill: #fff3df;
    stroke: var(--accent, #ff9f1a);
  }
  .hole {
    fill: #d9dde3;
    stroke: #b4bcc6;
    stroke-width: 0.8;
  }
  .axle {
    fill: #c0392b;
  }
  .needle {
    fill: #c0392b;
  }
  .face {
    fill: #f6f7f9;
    stroke: #c9d0d8;
    stroke-width: 1.5;
  }
  .lbl {
    font-size: 8px;
    text-anchor: middle;
    fill: #8a939e;
  }
  .body {
    fill: #fbfbfc;
    stroke: #8e98a3;
    stroke-width: 1.6;
  }
  .dragging .body {
    fill: #fff3df;
    stroke: var(--accent, #ff9f1a);
  }
  .wheel {
    fill: #3a4048;
  }
  .eye {
    fill: #7d8791;
  }
</style>
