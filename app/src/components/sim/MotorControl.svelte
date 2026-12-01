<script lang="ts">
  // Motor port control: draggable dial (hand-turning) + degrees and power read-out.
  import { app } from '../../lib/state.svelte';
  import { t } from '../../lib/i18n';
  import { sim } from '../../lib/sim/controller.svelte';
  import { MOTOR_PORTS } from '../../lib/types';
  import MotorDial from '../MotorDial.svelte';
  import Hand from '@lucide/svelte/icons/hand';

  interface Props {
    /** 0..3 = A..D */
    index: number;
  }
  let { index }: Props = $props();

  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);
  const port = $derived(MOTOR_PORTS[index]);
  const m = $derived(sim.motors[index]);
  const deg = $derived(Math.round(m.deg));
  const count = $derived(Math.round(m.count));
  const pw = $derived(Math.round(m.power));
</script>

<div class="motor">
  <MotorDial
    angle={m.deg}
    power={m.power}
    testid="motor-dial-{port}"
    label={tr('sim.motor.dial', { port })}
    help={tr('sim.motor.help', { port })}
    ongrab={() => sim.grabMotor(index)}
    onturn={(d) => sim.turnMotor(index, d)}
    onrelease={() => sim.releaseMotor(index)}
  />
  <div class="readout">
    <div class="deg" data-testid="motor-deg-{port}" title={tr('sim.motor.count_help')}>{count}°</div>
    {#if count !== deg}<div class="shaft" title={tr('sim.motor.shaft_help')}>{tr('sim.motor.shaft', { deg })}</div>{/if}
    <div class="pow" class:on={pw !== 0} class:neg={pw < 0} title={tr('sim.motor.help', { port })}>
      {tr('sim.motor.power')} {pw}%
    </div>
    {#if m.held}<div class="hand"><Hand size={14} aria-hidden="true" />{tr('sim.motor.hand')}</div>{/if}
  </div>
</div>

<style>
  .motor {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .readout {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .deg {
    font-size: 18px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .shaft {
    font-size: 11px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .pow {
    font-size: 12px;
    color: var(--muted, #637083);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .pow.on {
    color: var(--ok, #2b9348);
    font-weight: 600;
  }
  .pow.on.neg {
    color: #e8590c;
  }
  .hand {
    display: flex;
    align-items: center;
    gap: 3px;
    font-size: 11px;
    color: var(--warn-text);
    white-space: nowrap;
  }
</style>
