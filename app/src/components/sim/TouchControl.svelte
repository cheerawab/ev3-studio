<script lang="ts">
  // Touch sensor: press-and-hold button (pointer: mouse/touch; keyboard: Space/Enter while focused)
  // and a "keep pressed" toggle for hands-free testing.
  import { app } from '../../lib/state.svelte';
  import { t } from '../../lib/i18n';
  import { sim } from '../../lib/sim/controller.svelte';
  import { touchPressed } from '../../lib/sim/sensors';

  interface Props {
    /** 1..4 */
    port: number;
  }
  let { port }: Props = $props();

  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);
  const s = $derived(sim.sensors[port - 1]);
  const pressed = $derived(touchPressed(s));
  const pointers = new Set<number>();

  function down(e: PointerEvent) {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    e.preventDefault();
    pointers.add(e.pointerId);
    sim.setSensorInput(port, { touchHeld: true });
  }
  function up(e: PointerEvent) {
    if (!pointers.delete(e.pointerId)) return;
    if (pointers.size === 0) sim.setSensorInput(port, { touchHeld: false });
  }
  function key(e: KeyboardEvent, isDown: boolean) {
    if (e.key !== ' ' && e.key !== 'Enter') return;
    e.preventDefault();
    if (isDown && e.repeat) return;
    sim.setSensorInput(port, { touchHeld: isDown });
  }
</script>

<div class="touch" title={tr('sim.touch.help')}>
  <button
    class="press"
    class:on={pressed}
    data-testid="touch-{port}"
    aria-pressed={pressed}
    aria-label={tr('sim.touch.button', { port })}
    onpointerdown={down}
    onpointerup={up}
    onpointercancel={up}
    onpointerleave={up}
    onkeydown={(e) => key(e, true)}
    onkeyup={(e) => key(e, false)}
    onblur={() => s.touchHeld && sim.setSensorInput(port, { touchHeld: false })}
    oncontextmenu={(e) => e.preventDefault()}
  >
    <span class="cap" aria-hidden="true"></span>
    <span class="txt">{pressed ? tr('sim.touch.pressed') : tr('sim.touch.hold')}</span>
  </button>
  <label class="latch">
    <input
      type="checkbox"
      data-testid="touch-latch-{port}"
      checked={s.touchLatched}
      onchange={(e) => sim.setSensorInput(port, { touchLatched: e.currentTarget.checked })}
    />
    {tr('sim.touch.latch')}
  </label>
</div>

<style>
  .touch {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }
  .press {
    width: 100%;
    min-height: 56px;
    border: 2px solid #c3cad3;
    border-radius: 14px;
    background: linear-gradient(#fdfdfe, #eceff3);
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    cursor: pointer;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
    font-size: 14px;
    font-weight: 600;
    color: var(--text, #1f2933);
    box-shadow: 0 2px 0 #c3cad3;
  }
  .press.on {
    border-color: #c0392b;
    background: linear-gradient(#ffe6e2, #ffd4cd);
    box-shadow: 0 0 0 #c3cad3;
    transform: translateY(2px);
  }
  .cap {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: #c0392b;
    box-shadow:
      0 3px 0 #8e2a20,
      inset 0 2px 2px rgba(255, 255, 255, 0.35);
  }
  .press.on .cap {
    box-shadow:
      0 1px 0 #8e2a20,
      inset 0 2px 3px rgba(0, 0, 0, 0.3);
    transform: translateY(2px);
  }
  .latch {
    font-size: 12px;
    color: var(--muted, #637083);
    display: flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
  }
</style>
