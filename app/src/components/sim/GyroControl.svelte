<script lang="ts">
  // Gyro sensor: angle dial (mode 0 = physical angle); the rate (mode 1) follows the drag speed and
  // decays to 0 (computed by the controller each frame while running).
  import { app } from '../../lib/state.svelte';
  import { t } from '../../lib/i18n';
  import { sim } from '../../lib/sim/controller.svelte';
  import MotorDial from '../MotorDial.svelte';

  interface Props {
    port: number;
  }
  let { port }: Props = $props();

  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);
  const s = $derived(sim.sensors[port - 1]);
</script>

<div class="gyro">
  <MotorDial
    kind="gyro"
    size={84}
    angle={s.gyroAngle}
    testid="gyro-dial-{port}"
    label={tr('sim.gyro.dial', { port })}
    help={tr('sim.gyro.help')}
    onturn={(d) => sim.setSensorInput(port, { gyroAngle: Math.round(d) })}
  />
  <div class="readout">
    <div class="row"><span>{tr('sim.gyro.angle')}</span><strong>{Math.round(s.gyroAngle)}°</strong></div>
    <div class="row"><span>{tr('sim.gyro.rate')}</span><strong>{Math.round(s.gyroRate)}{tr('sim.unit.dps')}</strong></div>
    <button class="reset" title={tr('sim.gyro.resetHelp')} onclick={() => sim.setSensorInput(port, { gyroAngle: 0 })}>
      {tr('sim.gyro.reset')}
    </button>
  </div>
</div>

<style>
  .gyro {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .readout {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12px;
    min-width: 0;
    flex: 1;
  }
  .row {
    display: flex;
    justify-content: space-between;
    gap: 6px;
    white-space: nowrap;
  }
  .row span {
    color: var(--muted, #637083);
  }
  .row strong {
    font-variant-numeric: tabular-nums;
  }
  .reset {
    align-self: flex-start;
    margin-top: 2px;
    font-size: 12px;
    padding: 1px 8px;
    border-radius: 6px;
    border: 1px solid var(--border, #d9dee8);
    background: var(--panel);
    cursor: pointer;
  }
</style>
