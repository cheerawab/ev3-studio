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

<section class="ports" aria-label={tr('sim.ports.title')} title={tr('sim.ports.help')}>
  <div class="group">
    {tr('sim.ports.motors')}
    {#if sim.status === 'running'}<span class="live">{tr('sim.ports.liveNote')}</span>{/if}
  </div>
  <div class="pick">
    {#each MOTOR_PORTS as port, i (port)}
      {@const dev = app.ports.motors[i]}
      <div class="cell" class:empty={dev === 'none'} data-testid="port-{port}">
        <span class="badge motor">{port}</span>
        <select
          value={dev}
          aria-label={tr('sim.ports.device', { port })}
          data-testid="port-select-{port}"
          onchange={(e) => sim.setMotorDevice(i, e.currentTarget.value as MotorDevice)}
        >
          {#each MOTOR_DEVICES as d (d)}<option value={d}>{tr(`sim.dev.${d}`)}</option>{/each}
        </select>
      </div>
    {/each}
  </div>
  {#if app.ports.motors.some((d) => d !== 'none')}
    <div class="grid">
      {#each MOTOR_PORTS as port, i (port)}
        {#if app.ports.motors[i] !== 'none'}
          <div class="card" data-testid="port-card-{port}">
            <div class="side">
              <span class="badge motor">{port}</span>
              <button
                class="port-reset"
                title={tr('sim.resetMotor', { port })}
                aria-label={tr('sim.resetMotor', { port })}
                data-testid="port-reset-{port}"
                onclick={() => sim.resetMotor(i)}
              ><RotateCcw size={13} aria-hidden="true" /></button>
            </div>
            <div class="main">
              <MotorControl index={i} />
              {#if sim.motorTypePending(i)}
                <div class="pending">{tr('sim.motor.pending')}</div>
              {/if}
            </div>
          </div>
        {/if}
      {/each}
    </div>
  {/if}

  <div class="group">{tr('sim.ports.sensors')}</div>
  <div class="pick">
    {#each SENSOR_PORTS as port, i (port)}
      {@const dev = app.ports.sensors[i]}
      <div class="cell" class:empty={dev === 'none'} data-testid="port-{port}">
        <span class="badge sensor">{port}</span>
        <select
          value={dev}
          aria-label={tr('sim.ports.device', { port })}
          data-testid="port-select-{port}"
          onchange={(e) => sim.setSensorDevice(port, e.currentTarget.value as SensorDevice)}
        >
          {#each SENSOR_DEVICES as d (d)}<option value={d}>{tr(`sim.dev.${d}`)}</option>{/each}
        </select>
      </div>
    {/each}
  </div>
  {#if app.ports.sensors.some((d) => d !== 'none')}
    <div class="grid">
      {#each SENSOR_PORTS as port, i (port)}
        {@const dev = app.ports.sensors[i]}
        {@const s = sim.sensors[i]}
        {#if dev !== 'none'}
          <div class="card" class:wide={dev === 'color'} data-testid="port-card-{port}">
            <div class="side">
              <span class="badge sensor">{port}</span>
              <button
                class="port-reset"
                title={tr('sim.resetSensor', { port })}
                aria-label={tr('sim.resetSensor', { port })}
                data-testid="port-reset-{port}"
                onclick={() => sim.resetSensor(port)}
              ><RotateCcw size={13} aria-hidden="true" /></button>
            </div>
            <div class="main">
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
              {#if dev !== 'touch' && keys.bind.on}
                <div class="keys" title={tr('sim.keys.help')}>
                  <Keyboard size={13} aria-hidden="true" />
                  {#if dev === 'gyro'}<RotateCcw size={12} aria-hidden="true" />{:else}<Minus size={12} aria-hidden="true" />{/if}
                  <KeyChip kind="sensor" index={i} slot={0} label={tr('sim.keys.less', { port })} />
                  <KeyChip kind="sensor" index={i} slot={1} label={tr('sim.keys.more', { port })} />
                  {#if dev === 'gyro'}<RotateCw size={12} aria-hidden="true" />{:else}<Plus size={12} aria-hidden="true" />{/if}
                </div>
              {/if}
            </div>
          </div>
        {/if}
      {/each}
    </div>
  {/if}
</section>

<style>
  .ports {
    padding: 4px 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .live {
    font-weight: 400;
    text-transform: none;
    color: var(--ok, #2b9348);
    margin-left: 6px;
  }
  .group {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted, #637083);
    letter-spacing: 0.02em;
    margin-top: 2px;
  }
  /* what is on the four ports: one row */
  .pick {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 4px;
  }
  .cell {
    display: flex;
    align-items: center;
    gap: 3px;
    min-width: 0;
  }
  /* controls only for what is plugged in, two side by side */
  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 5px;
    align-items: start;
  }
  .card {
    border: 1px solid var(--border, #d9dee8);
    border-radius: var(--radius, 8px);
    background: var(--panel, #fff);
    padding: 5px;
    display: flex;
    gap: 5px;
    min-width: 0;
  }
  .card.wide {
    grid-column: 1 / -1;
  }
  .side {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    flex: none;
  }
  .main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    justify-content: center;
  }
  .badge {
    flex: none;
    width: 18px;
    height: 20px;
    border-radius: 5px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 11px;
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
    opacity: 0.55;
  }
  select {
    flex: 1;
    min-width: 0;
    font: inherit;
    font-size: 12px;
    padding: 1px 0 1px 2px;
    height: 22px;
    border: 1px solid var(--border, #d9dee8);
    border-radius: 5px;
    background: var(--panel);
    color: var(--text, #1f2933);
  }
  .empty select {
    color: var(--muted, #637083);
  }
  .port-reset {
    flex: none;
    width: 18px;
    height: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: 0;
    border-radius: 5px;
    background: none;
    color: var(--muted, #637083);
    cursor: pointer;
  }
  .port-reset:hover {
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
