<script lang="ts">
  // Simulator panel: state/time bar, an ORIGINAL drawing of an EV3-like brick (LCD, 6 buttons,
  // status light, port sockets), error message and performance numbers. The program is started by
  // the toolbar (sim.start); this panel only shows it and forwards button input.
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { sim, type SimButton } from '../lib/sim/controller.svelte';
  import { MOTOR_PORTS, SENSOR_PORTS } from '../lib/types';
  import LcdCanvas from './sim/LcdCanvas.svelte';
  import BrickButtons from './sim/BrickButtons.svelte';
  import Play from '@lucide/svelte/icons/play';
  import Pause from '@lucide/svelte/icons/pause';
  import Square from '@lucide/svelte/icons/square';
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import { resetSim } from '../lib/actions.svelte';

  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);

  let brick = $state<HTMLDivElement>();

  const KEYS: Record<string, SimButton> = {
    ArrowUp: 'up',
    ArrowDown: 'down',
    ArrowLeft: 'left',
    ArrowRight: 'right',
    Enter: 'enter',
    Backspace: 'back',
  };
  const keyHeld = new Set<SimButton>();

  function keydown(e: KeyboardEvent) {
    const b = KEYS[e.key];
    if (!b || e.altKey || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    if (e.repeat || keyHeld.has(b)) return;
    keyHeld.add(b);
    sim.pressButton(b, true);
  }
  function keyup(e: KeyboardEvent) {
    const b = KEYS[e.key];
    if (!b || !keyHeld.has(b)) return;
    e.preventDefault();
    keyHeld.delete(b);
    sim.pressButton(b, false);
  }
  function blur() {
    for (const b of keyHeld) sim.pressButton(b, false);
    keyHeld.clear();
  }

  /** status pill icon: paused, running, finished, error, otherwise idle (stopped) */
  const StateIcon = $derived(
    sim.paused ? Pause : sim.status === 'running' ? Play : sim.status === 'finished' ? CircleCheck : sim.status === 'error' ? TriangleAlert : Square,
  );
  /** solid glyphs (play, pause, stop square) are filled; outline icons (check, warning) are not */
  const stateFilled = $derived(sim.paused || sim.status === 'running' || sim.status === 'idle');
  const stateLabel = $derived(sim.paused ? tr('sim.status.paused') : tr(`sim.status.${sim.status}`));

  function fmtTime(s: number): string {
    const tenths = Math.floor(Math.max(0, s) * 10);
    const m = Math.floor(tenths / 600);
    const rest = (tenths % 600) / 10;
    return `${m}:${rest < 10 ? '0' : ''}${rest.toFixed(1)}`;
  }
  const timeText = $derived(fmtTime(sim.time));

  const st = $derived(sim.stats);
  function fmtIps(v: number): string {
    if (v >= 1e6) return `${(v / 1e6).toFixed(2)} M`;
    if (v >= 1e3) return `${(v / 1e3).toFixed(1)} k`;
    return v.toFixed(0);
  }
</script>

<section class="sim" aria-label={tr('sim.title')}>
  <div class="bar">
    <span class="state s-{sim.paused ? 'paused' : sim.status}" title={tr('sim.statusHelp')} data-testid="sim-state">
      <StateIcon size={14} fill={stateFilled ? 'currentColor' : 'none'} aria-hidden="true" />{stateLabel}
    </span>
    <span class="name" title={sim.programName}>{sim.status === 'idle' ? '' : sim.programName}</span>
    <span class="time" title={tr('sim.timeHelp')} data-testid="sim-time">{timeText}</span>
    {#if sim.status === 'running'}
      <button class="stop" title={tr('sim.stopHelp')} onclick={() => sim.stop()} data-testid="sim-stop"><Square size={14} fill="currentColor" aria-hidden="true" />{tr('sim.stop')}</button>
    {/if}
    <button class="reset" title={tr('sim.resetHelp')} aria-label={tr('sim.reset')} onclick={resetSim} data-testid="sim-reset">
      <RotateCcw size={14} aria-hidden="true" /><span class="label">{tr('sim.reset')}</span>
    </button>
  </div>

  <!-- The brick is a keyboard target (arrows/Enter/Backspace = brick buttons) while focused. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="brick"
    bind:this={brick}
    tabindex="0"
    role="application"
    aria-label={tr('sim.brick')}
    title={tr('sim.btnHelp')}
    onkeydown={keydown}
    onkeyup={keyup}
    onblur={blur}
  >
    <div class="sockets top" aria-hidden="true">
      {#each MOTOR_PORTS as p, i (p)}
        <span class:used={app.ports.motors[i] !== 'none'}>{p}</span>
      {/each}
    </div>
    <div class="bezel">
      <LcdCanvas />
    </div>
    <BrickButtons onfocus={() => brick?.focus({ preventScroll: true })} />
    <div class="sockets bottom" aria-hidden="true">
      {#each SENSOR_PORTS as p, i (p)}
        <span class:used={app.ports.sensors[i] !== 'none'}>{p}</span>
      {/each}
    </div>
  </div>

  {#if sim.status === 'error'}
    <div class="error" role="alert" data-testid="sim-error">
      <strong>{tr('sim.errorTitle')}</strong>
      <span>{sim.error}</span>
    </div>
  {:else if sim.status === 'finished'}
    <div class="note">{tr('sim.finishedHint')}</div>
  {/if}

  {#if st.windowMs > 0}
    <details class="stats" title={tr('sim.stats.help')}>
      <summary>{tr('sim.stats.title')}: {st.uiFps.toFixed(0)} fps · {st.realtimeRatio.toFixed(2)}×</summary>
      <dl>
        <dt>{tr('sim.stats.fps')}</dt>
        <dd>{st.uiFps.toFixed(1)} /s</dd>
        <dt>{tr('sim.stats.lcd')}</dt>
        <dd>{st.lcdPushesPerSec.toFixed(1)} /s</dd>
        <dt>{tr('sim.stats.ratio')}</dt>
        <dd>{st.realtimeRatio.toFixed(3)}×</dd>
        <dt>{tr('sim.stats.ips')}</dt>
        <dd>{fmtIps(st.instructionsPerSec)}</dd>
        <dt>{tr('sim.stats.step')}</dt>
        <dd>{st.stepMsAvg.toFixed(2)} ms (max {st.stepMsMax.toFixed(1)})</dd>
      </dl>
    </details>
  {/if}
</section>

<style>
  .sim {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px 0 4px;
    user-select: none;
    -webkit-user-select: none;
    container-type: inline-size;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 8px;
    min-height: 28px;
    font-size: 13px;
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 9px;
    border-radius: 999px;
    background: var(--panel-2);
    color: var(--muted, #637083);
    font-weight: 600;
    white-space: nowrap;
  }
  .state :global(svg) {
    flex: none;
  }
  .state.s-running {
    background: var(--ok-bg);
    color: var(--ok, #2b9348);
  }
  .state.s-finished {
    background: var(--info-bg);
    color: var(--accent-2, #2f6fde);
  }
  .state.s-error {
    background: var(--err-bg);
    color: var(--error, #e5383b);
  }
  .state.s-paused {
    background: var(--warn-bg);
    color: var(--warn-text);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted, #637083);
  }
  .time {
    font-variant-numeric: tabular-nums;
    font-family: ui-monospace, 'SF Mono', Menlo, Consolas, monospace;
    font-size: 14px;
  }
  .stop,
  .reset {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border: 1px solid var(--border, #d9dee8);
    background: var(--panel);
    border-radius: 6px;
    padding: 2px 8px;
    cursor: pointer;
    font-size: 12px;
    white-space: nowrap;
    flex: none;
  }
  .stop:hover {
    border-color: var(--error, #e5383b);
    color: var(--error, #e5383b);
  }
  .reset:hover {
    border-color: var(--accent-2, #2f6fde);
    color: var(--accent-2, #2f6fde);
  }
  /* narrow panel: the reset button keeps only its icon (name in the tooltip / aria-label) */
  @container (max-width: 359px) {
    .reset .label {
      display: none;
    }
    .reset {
      padding: 3px 6px;
    }
  }
  .brick {
    border: 2px solid #7c838c;
    border-radius: 22px;
    overflow: hidden;
    background: linear-gradient(180deg, #f4f5f7 0%, #e3e6ea 100%);
    box-shadow:
      0 2px 6px rgba(0, 0, 0, 0.12),
      inset 0 -3px 0 rgba(0, 0, 0, 0.06);
    outline: none;
  }
  .brick:focus-visible {
    box-shadow:
      0 0 0 3px var(--accent, #ff9f1a),
      0 2px 6px rgba(0, 0, 0, 0.12);
  }
  .bezel {
    background: linear-gradient(180deg, #30363d, #262b31);
    padding: 10px 0;
  }
  .sockets {
    display: flex;
    justify-content: space-around;
    padding: 3px 28px;
    background: #2a2f35;
  }
  .sockets.bottom {
    background: #d5d9de;
  }
  .sockets span {
    width: 26px;
    height: 13px;
    border-radius: 3px;
    font-size: 9px;
    line-height: 13px;
    text-align: center;
    font-weight: 700;
    color: #8d949c;
    background: #3c424a;
  }
  .sockets.bottom span {
    background: #c2c7cd;
    color: #6f7780;
  }
  .sockets span.used {
    color: #1f2933;
    background: var(--accent, #ff9f1a);
  }
  .error {
    margin: 0 8px;
    padding: 8px 10px;
    border-radius: var(--radius, 8px);
    background: var(--err-bg);
    color: var(--err-text);
    font-size: 13px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    user-select: text;
    -webkit-user-select: text;
    word-break: break-word;
  }
  .note {
    margin: 0 8px;
    font-size: 12px;
    color: var(--muted, #637083);
  }
  .stats {
    margin: 0 8px;
    font-size: 11px;
    color: var(--muted, #637083);
  }
  .stats summary {
    cursor: pointer;
  }
  .stats dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 1px 10px;
    margin: 4px 0 0;
  }
  .stats dt {
    margin: 0;
  }
  .stats dd {
    margin: 0;
    font-variant-numeric: tabular-nums;
    text-align: right;
  }
</style>
