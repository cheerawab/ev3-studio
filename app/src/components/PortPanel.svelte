<script lang="ts">
  // Port panel: the device on each port (writes app.ports in place) and live controls for the
  // configured devices. Sensor changes apply to a running simulation immediately; motor types at
  // the next start.
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { sim } from '../lib/sim/controller.svelte';
  import { US_MAX_CM } from '../lib/sim/sensors';
  import { MOTOR_PORTS, SENSOR_PORTS, type MotorDevice, type SensorDevice } from '../lib/types';
  import MotorControl from './sim/MotorControl.svelte';
  import TouchControl from './sim/TouchControl.svelte';
  import ColorControl from './sim/ColorControl.svelte';
  import SliderControl from './sim/SliderControl.svelte';
  import GyroControl from './sim/GyroControl.svelte';
  import KeyChip from './sim/KeyChip.svelte';
  import { keys } from '../lib/sim/keys.svelte';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import RotateCw from '@lucide/svelte/icons/rotate-cw';
  import Keyboard from '@lucide/svelte/icons/keyboard';
  import Minus from '@lucide/svelte/icons/minus';
  import Plus from '@lucide/svelte/icons/plus';

  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);

  const MOTOR_DEVICES: MotorDevice[] = ['none', 'large', 'medium'];
  const SENSOR_DEVICES: SensorDevice[] = ['none', 'touch', 'color', 'ultrasonic', 'gyro', 'infrared'];
</script>

<section class="ports" aria-label={tr('sim.ports.title')}>
  <header title={tr('sim.ports.help')}>
    <h3>{tr('sim.ports.title')}</h3>
    {#if sim.status === 'running'}<span class="live">{tr('sim.ports.liveNote')}</span>{/if}
  </header>

  <div class="group">{tr('sim.ports.motors')}</div>
  <div class="grid">
    {#each MOTOR_PORTS as port, i (port)}
      {@const dev = app.ports.motors[i]}
      <div class="card" class:empty={dev === 'none'} data-testid="port-{port}">
        <div class="head">
          <span class="badge motor">{port}</span>
          <select
            value={dev}
            aria-label={tr('sim.ports.device', { port })}
            data-testid="port-select-{port}"
            onchange={(e) => sim.setMotorDevice(i, e.currentTarget.value as MotorDevice)}
          >
            {#each MOTOR_DEVICES as d (d)}<option value={d}>{tr(`sim.dev.${d}`)}</option>{/each}
          </select>
          {#if dev !== 'none'}
            <button
              class="port-reset"
              title={tr('sim.resetMotor', { port })}
              aria-label={tr('sim.resetMotor', { port })}
              data-testid="port-reset-{port}"
              onclick={() => sim.resetMotor(i)}
            ><RotateCcw size={14} aria-hidden="true" /></button>
          {/if}
        </div>
        {#if dev !== 'none'}
          <MotorControl index={i} />
          {#if keys.bind.on}
            <div class="keys" title={tr('sim.keys.help')}>
              <Keyboard size={14} aria-hidden="true" />
              <RotateCcw size={12} aria-hidden="true" />
              <KeyChip kind="motor" index={i} slot={0} label={tr('sim.keys.motor0', { port })} />
              <KeyChip kind="motor" index={i} slot={1} label={tr('sim.keys.motor1', { port })} />
              <RotateCw size={12} aria-hidden="true" />
            </div>
          {/if}
        {/if}
        {#if sim.motorTypePending(i)}
          <div class="pending">{tr('sim.motor.pending')}</div>
        {/if}
      </div>
    {/each}
  </div>

  <div class="group">{tr('sim.ports.sensors')}</div>
  <div class="grid">
    {#each SENSOR_PORTS as port, i (port)}
      {@const dev = app.ports.sensors[i]}
      {@const s = sim.sensors[i]}
      <div class="card" class:empty={dev === 'none'} class:wide={dev === 'color'} data-testid="port-{port}">
        <div class="head">
          <span class="badge sensor">{port}</span>
          <select
            value={dev}
            aria-label={tr('sim.ports.device', { port })}
            data-testid="port-select-{port}"
            onchange={(e) => sim.setSensorDevice(port, e.currentTarget.value as SensorDevice)}
          >
            {#each SENSOR_DEVICES as d (d)}<option value={d}>{tr(`sim.dev.${d}`)}</option>{/each}
          </select>
          {#if dev !== 'none'}
            <button
              class="port-reset"
              title={tr('sim.resetSensor', { port })}
              aria-label={tr('sim.resetSensor', { port })}
              data-testid="port-reset-{port}"
              onclick={() => sim.resetSensor(port)}
            ><RotateCcw size={14} aria-hidden="true" /></button>
          {/if}
        </div>
        {#if dev === 'touch'}
          <TouchControl {port} />
        {:else if dev === 'color'}
          <ColorControl {port} />
        {:else if dev === 'ultrasonic'}
          <SliderControl
            label={tr('sim.us.distance')}
            value={s.distanceCm}
            min={0}
            max={US_MAX_CM}
            unit={' ' + tr('sim.unit.cm')}
            extra="{(s.distanceCm / 2.54).toFixed(1)} {tr('sim.unit.in')}"
            help={tr('sim.us.help')}
            testid="distance-{port}"
            oninput={(v) => sim.setSensorInput(port, { distanceCm: v })}
          />
        {:else if dev === 'infrared'}
          <SliderControl
            label={tr('sim.ir.proximity')}
            value={s.proximity}
            min={0}
            max={100}
            help={tr('sim.ir.help')}
            testid="proximity-{port}"
            oninput={(v) => sim.setSensorInput(port, { proximity: v })}
          />
        {:else if dev === 'gyro'}
          <GyroControl {port} />
        {/if}
        {#if dev !== 'none' && keys.bind.on}
          <div class="keys" title={tr('sim.keys.help')}>
            <Keyboard size={14} aria-hidden="true" />
            {#if dev === 'touch'}
              <KeyChip kind="sensor" index={i} slot={0} label={tr('sim.keys.touch', { port })} />
            {:else}
              {#if dev === 'gyro'}<RotateCcw size={12} aria-hidden="true" />{:else}<Minus size={12} aria-hidden="true" />{/if}
              <KeyChip kind="sensor" index={i} slot={0} label={tr('sim.keys.less', { port })} />
              <KeyChip kind="sensor" index={i} slot={1} label={tr('sim.keys.more', { port })} />
              {#if dev === 'gyro'}<RotateCw size={12} aria-hidden="true" />{:else}<Plus size={12} aria-hidden="true" />{/if}
            {/if}
          </div>
        {/if}
      </div>
    {/each}
  </div>
</section>

<style>
  .ports {
    padding: 4px 8px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  header {
    display: flex;
    align-items: baseline;
    gap: 8px;
    flex-wrap: wrap;
  }
  h3 {
    margin: 0;
    font-size: 14px;
  }
  .live {
    font-size: 11px;
    color: var(--ok, #2b9348);
  }
  .group {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted, #637083);
    text-transform: uppercase;
    letter-spacing: 0.02em;
    margin-top: 2px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(164px, 1fr));
    gap: 6px;
    align-items: start;
  }
  .card {
    border: 1px solid var(--border, #d9dee8);
    border-radius: var(--radius, 8px);
    background: var(--panel, #fff);
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .card.empty {
    background: transparent;
    border-style: dashed;
  }
  .card.wide {
    grid-column: 1 / -1;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .badge {
    flex: none;
    width: 22px;
    height: 22px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 12px;
    font-weight: 700;
    color: #fff;
  }
  .badge.motor {
    background: #3a4048;
  }
  .badge.sensor {
    background: #7a828c;
  }
  .empty .badge {
    opacity: 0.6;
  }
  select {
    flex: 1;
    min-width: 0;
    font: inherit;
    font-size: 13px;
    padding: 2px 4px;
    border: 1px solid var(--border, #d9dee8);
    border-radius: 6px;
    background: var(--panel);
    color: var(--text, #1f2933);
  }
  .port-reset {
    flex: none;
    width: 24px;
    height: 24px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: 1px solid var(--border, #d9dee8);
    border-radius: 6px;
    background: var(--panel);
    color: var(--muted, #637083);
    cursor: pointer;
  }
  .port-reset:hover {
    border-color: var(--accent-2, #2f6fde);
    color: var(--accent-2, #2f6fde);
  }
  .keys {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    color: var(--muted, #637083);
  }
  .pending {
    font-size: 11px;
    color: var(--warn-text);
  }
</style>
