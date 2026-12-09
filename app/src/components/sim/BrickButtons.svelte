<script lang="ts">
  // The six brick buttons (original drawing): back at the top left, a direction pad with the
  // center button, surrounded by the status light. Press-and-hold with mouse or touch (pointer
  // events, several fingers at once); the keyboard is handled by Simulator.svelte.
  import { app } from '../../lib/state.svelte';
  import { t } from '../../lib/i18n';
  import { sim, type SimButton } from '../../lib/sim/controller.svelte';
  import { LED_CSS, ledInfo } from '../../lib/sim/led';
  import ChevronUp from '@lucide/svelte/icons/chevron-up';
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import ChevronLeft from '@lucide/svelte/icons/chevron-left';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';

  interface Props {
    /** Focus the brick (keyboard input) when a button is pressed. */
    onfocus?: () => void;
  }
  let { onfocus }: Props = $props();

  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);

  const led = $derived(ledInfo(sim.led));
  const ledColor = $derived(led.color ? LED_CSS[led.color] : 'transparent');
  const ledLabel = $derived(
    led.color ? tr(`sim.led.${led.mode}`, { color: tr(`sim.led.${led.color}`) }) : tr('sim.led.off'),
  );

  /** pointerId -> button held by that pointer */
  const held = new Map<number, SimButton>();

  function down(b: SimButton, e: PointerEvent) {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    e.preventDefault();
    onfocus?.();
    held.set(e.pointerId, b);
    sim.pressButton(b, true);
  }

  function up(e: PointerEvent) {
    const b = held.get(e.pointerId);
    if (!b) return;
    held.delete(e.pointerId);
    for (const other of held.values()) if (other === b) return;
    sim.pressButton(b, false);
  }

  const pad: { b: SimButton; cls: string; icon: typeof ChevronUp | null }[] = [
    { b: 'up', cls: 'up', icon: ChevronUp },
    { b: 'left', cls: 'left', icon: ChevronLeft },
    { b: 'enter', cls: 'enter', icon: null },
    { b: 'right', cls: 'right', icon: ChevronRight },
    { b: 'down', cls: 'down', icon: ChevronDown },
  ];
</script>

<div class="controls">
  <div class="side side-l">
    <button
      class="key back"
      class:pressed={sim.pressed.back}
      tabindex="-1"
      data-testid="btn-back"
      aria-label={tr('sim.btn.back')}
      title={tr('sim.backHelp')}
      onpointerdown={(e) => down('back', e)}
      onpointerup={up}
      onpointercancel={up}
      onpointerleave={up}
      oncontextmenu={(e) => e.preventDefault()}
    >
      <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
        <path d="M9 7 4 12l5 5M4.5 12H15a5 5 0 0 1 0 10h-2" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    </button>
  </div>

  <div class="ring {led.mode}" style:--led={ledColor} role="img" aria-label={ledLabel} title={ledLabel}>
    <div class="glow" aria-hidden="true"></div>
    <div class="pad">
      {#each pad as k (k.b)}
        <button
          class="key {k.cls}"
          class:pressed={sim.pressed[k.b]}
          tabindex="-1"
          data-testid="btn-{k.b}"
          aria-label={tr(`sim.btn.${k.b}`)}
          title={tr('sim.btnHelp')}
          onpointerdown={(e) => down(k.b, e)}
          onpointerup={up}
          onpointercancel={up}
          onpointerleave={up}
          oncontextmenu={(e) => e.preventDefault()}
        >
          {#if k.icon}<k.icon size={18} strokeWidth={3} aria-hidden="true" />{/if}
        </button>
      {/each}
    </div>
  </div>

  <div class="side side-r" aria-hidden="true">
    <div class="grill">
      {#each [0, 1, 2, 3, 4] as i (i)}<span></span>{/each}
    </div>
  </div>
</div>

<style>
  .controls {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    padding: 12px 8px 10px;
    /* the pad is drawn large; shown at three quarters so the panel below fits */
    zoom: 0.74;
  }
  .side {
    display: flex;
    align-self: stretch;
  }
  .side-l {
    justify-content: center;
    align-items: flex-start;
  }
  .side-r {
    justify-content: center;
    align-items: center;
  }
  .grill {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .grill span {
    display: block;
    width: 34px;
    height: 4px;
    border-radius: 2px;
    background: #b9bec5;
    box-shadow: inset 0 1px 1px rgba(0, 0, 0, 0.25);
  }
  .key {
    border: none;
    margin: 0;
    padding: 0;
    color: #d5dbe2;
    background: linear-gradient(#636b75, #4a515a);
    box-shadow: 0 2px 0 #2a2f35, inset 0 1px 0 rgba(255, 255, 255, 0.18);
    cursor: pointer;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 13px;
    line-height: 1;
  }
  .key.pressed {
    background: linear-gradient(#3e444c, #50575f);
    box-shadow: 0 0 0 #2a2f35, inset 0 2px 3px rgba(0, 0, 0, 0.45);
    transform: translateY(2px);
    color: #fff;
  }
  .back {
    width: 54px;
    height: 36px;
    border-radius: 10px 10px 18px 10px;
    margin-top: 2px;
  }
  .ring {
    position: relative;
    padding: 6px;
    border-radius: 34px;
    background: #2c3137;
  }
  .glow {
    position: absolute;
    inset: 0;
    border-radius: 34px;
    border: 5px solid var(--led);
    box-shadow:
      0 0 12px var(--led),
      inset 0 0 8px var(--led);
    opacity: 1;
    pointer-events: none;
  }
  .ring.off .glow {
    border-color: #454b53;
    box-shadow: none;
  }
  .ring.flash .glow {
    animation: led-flash 0.5s steps(1, end) infinite;
  }
  .ring.pulse .glow {
    animation: led-pulse 1s ease-in-out infinite;
  }
  @keyframes led-flash {
    0% {
      opacity: 1;
    }
    50% {
      opacity: 0.12;
    }
  }
  @keyframes led-pulse {
    0%,
    100% {
      opacity: 0.25;
    }
    50% {
      opacity: 1;
    }
  }
  .pad {
    position: relative;
    display: grid;
    grid-template-columns: 44px 58px 44px;
    grid-template-rows: 38px 48px 38px;
    gap: 5px;
    padding: 9px;
    border-radius: 28px;
    background: #3a4048;
  }
  .key.up {
    grid-area: 1 / 2;
    border-radius: 16px 16px 6px 6px;
  }
  .key.down {
    grid-area: 3 / 2;
    border-radius: 6px 6px 16px 16px;
  }
  .key.left {
    grid-area: 2 / 1;
    border-radius: 16px 6px 6px 16px;
  }
  .key.right {
    grid-area: 2 / 3;
    border-radius: 6px 16px 16px 6px;
  }
  .key.enter {
    grid-area: 2 / 2;
    border-radius: 12px;
    background: linear-gradient(#9aa2ab, #7c848d);
    box-shadow: 0 2px 0 #3c4248, inset 0 1px 0 rgba(255, 255, 255, 0.3);
  }
  .key.enter.pressed {
    background: linear-gradient(#6f777f, #858d96);
    box-shadow: inset 0 2px 3px rgba(0, 0, 0, 0.45);
  }
</style>
