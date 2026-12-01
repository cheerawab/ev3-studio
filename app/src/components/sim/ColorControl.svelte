<script lang="ts">
  // Colour sensor: the 8 EV3 colours (mode 2) + reflected (mode 0) and ambient (mode 1) sliders.
  // Picking a colour also moves the reflected slider to a typical value for that colour.
  import { app } from '../../lib/state.svelte';
  import { t } from '../../lib/i18n';
  import { sim } from '../../lib/sim/controller.svelte';
  import { EV3_COLORS, TYPICAL_REFLECTED } from '../../lib/sim/sensors';
  import SliderControl from './SliderControl.svelte';

  interface Props {
    port: number;
  }
  let { port }: Props = $props();

  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);
  const s = $derived(sim.sensors[port - 1]);

  function pick(id: number) {
    sim.setSensorInput(port, { color: id, reflected: TYPICAL_REFLECTED[id] ?? s.reflected });
  }
</script>

<div class="color" title={tr('sim.color.help')}>
  <div class="lbl">{tr('sim.color.pick')}: <strong>{tr(`sim.color.${s.color}`)}</strong></div>
  <div class="swatches" role="radiogroup" aria-label={tr('sim.color.pick')}>
    {#each EV3_COLORS as c (c.id)}
      <button
        class="sw"
        class:none={c.id === 0}
        class:sel={s.color === c.id}
        style:--c={c.css}
        role="radio"
        aria-checked={s.color === c.id}
        aria-label={tr(`sim.color.${c.id}`)}
        title={tr(`sim.color.${c.id}`)}
        data-testid="color-{port}-{c.id}"
        onclick={() => pick(c.id)}
      ></button>
    {/each}
  </div>
  <div class="sliders">
    <SliderControl
      label={tr('sim.color.reflected')}
      value={s.reflected}
      min={0}
      max={100}
      unit="%"
      testid="reflected-{port}"
      oninput={(v) => sim.setSensorInput(port, { reflected: v })}
    />
    <SliderControl
      label={tr('sim.color.ambient')}
      value={s.ambient}
      min={0}
      max={100}
      unit="%"
      testid="ambient-{port}"
      oninput={(v) => sim.setSensorInput(port, { ambient: v })}
    />
  </div>
</div>

<style>
  .color {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .lbl {
    font-size: 12px;
    color: var(--muted, #637083);
  }
  .lbl strong {
    color: var(--text, #1f2933);
  }
  .swatches {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 5px;
  }
  .sw {
    aspect-ratio: 1;
    min-width: 0;
    border-radius: 7px;
    border: 2px solid #c7ced6;
    background: var(--c);
    cursor: pointer;
    padding: 0;
  }
  .sw.none {
    background:
      linear-gradient(to top right, transparent calc(50% - 1.5px), #d0453a calc(50% - 1.5px), #d0453a calc(50% + 1.5px), transparent calc(50% + 1.5px)),
      #f3f4f6;
  }
  .sw.sel {
    border-color: var(--accent-2, #2f6fde);
    box-shadow: 0 0 0 2px var(--accent-2, #2f6fde);
  }
  .sliders {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
</style>
