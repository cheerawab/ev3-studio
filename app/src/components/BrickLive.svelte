<script lang="ts">
  // What the connected brick has on its ports right now (desktop only): device, value, battery.
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { platform } from '../lib/platform';
  import { brickState } from '../lib/platform/brickState.svelte';
  import { LivePoller, deviceName, live, motorDevice, present, sensorDevice, sensorText, setLiveOn } from '../lib/platform/brickLive.svelte';
  import { sim } from '../lib/sim/controller.svelte';
  import { MOTOR_PORTS, SENSOR_PORTS } from '../lib/types';
  import Radio from '@lucide/svelte/icons/radio';
  import BatteryMedium from '@lucide/svelte/icons/battery-medium';

  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);

  let hidden = $state(typeof document !== 'undefined' && document.visibilityState === 'hidden');
  const poller = new LivePoller({
    read: () => platform.brick!.ports(),
    wanted: () => brickState.connected && live.on && !hidden,
    setTimer: (cb, ms) => setTimeout(cb, ms),
    clearTimer: (id) => clearTimeout(id as ReturnType<typeof setTimeout>),
    onData: (d) => {
      live.data = d;
      live.error = '';
      brickState.battery = d.battery.level_percent;
    },
    onError: (m) => {
      live.error = m;
    },
  });

  $effect(() => {
    void [brickState.connected, live.on, hidden];
    if (!brickState.connected) {
      live.data = null;
      live.error = '';
    }
    poller.kick();
    return () => poller.stop();
  });

  function visibility() {
    hidden = document.visibilityState === 'hidden';
  }

  let applied = $state(false);
  function apply() {
    const d = live.data;
    if (!d) return;
    d.motors.forEach((m, i) => {
      const dev = motorDevice(m.type);
      if (dev) sim.setMotorDevice(i, dev);
    });
    d.sensors.forEach((s, i) => {
      const dev = sensorDevice(s.type);
      if (dev) sim.setSensorDevice(i + 1, dev);
    });
    applied = true;
    setTimeout(() => (applied = false), 2000);
  }
</script>

<svelte:document onvisibilitychange={visibility} />

{#if brickState.connected}
  <section class="live" aria-label={tr('live.title')} data-testid="brick-live">
    <header title={tr('live.help')}>
      <Radio size={15} aria-hidden="true" />
      <h3>{tr('live.title')}</h3>
      <span class="name">{brickState.name}</span>
      <label class="switch"><input type="checkbox" checked={live.on} onchange={(e) => setLiveOn(e.currentTarget.checked)} data-testid="live-on" /> {tr('live.show')}</label>
    </header>
    {#if live.on}
      {#if live.error}<div class="err" role="alert">{live.error}</div>{/if}
      {#if live.data}
        {@const d = live.data}
        <div class="grid">
          {#each MOTOR_PORTS as port, i (port)}
            {@const m = d.motors[i]}
            <div class="cell" class:empty={!present(m.type)} data-testid="live-{port}">
              <span class="badge motor">{port}</span>
              <span class="dev">{deviceName(m.type, tr)}</span>
              {#if present(m.type)}
                <span class="val">{m.degrees}°</span>
                <span class="sub">{tr('live.speed', { n: m.speed })}</span>
              {/if}
            </div>
          {/each}
          {#each SENSOR_PORTS as port, i (port)}
            {@const s = d.sensors[i]}
            <div class="cell" class:empty={!present(s.type)} data-testid="live-{port}">
              <span class="badge sensor">{port}</span>
              <span class="dev">{deviceName(s.type, tr)}</span>
              {#if present(s.type)}
                {@const [what, value] = sensorText(s, tr)}
                <span class="val">{value}</span>
                {#if what !== deviceName(s.type, tr)}<span class="sub">{what}</span>{/if}
              {/if}
            </div>
          {/each}
        </div>
        <div class="foot">
          <span class="bat"><BatteryMedium size={15} aria-hidden="true" />{tr('live.battery', { pct: d.battery.level_percent, v: d.battery.voltage.toFixed(1) })}</span>
          <button onclick={apply} title={tr('live.apply_help')} data-testid="live-apply">{applied ? tr('live.applied') : tr('live.apply')}</button>
        </div>
      {:else if !live.error}
        <div class="wait">{tr('live.waiting')}</div>
      {/if}
    {/if}
  </section>
{/if}

<style>
  .live {
    margin: 4px 8px 2px;
    padding: 6px 8px 8px;
    border: 1px solid var(--border, #d9dee8);
    border-radius: var(--radius, 8px);
    background: var(--panel-2);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  header {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--ok, #2b9348);
  }
  h3 {
    margin: 0;
    font-size: 14px;
    color: var(--text, #1f2933);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--muted, #637083);
  }
  .switch {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    color: var(--muted, #637083);
    cursor: pointer;
    white-space: nowrap;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 4px;
  }
  .cell {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
    padding: 4px 2px;
    border: 1px solid var(--border, #d9dee8);
    border-radius: 6px;
    background: var(--panel, #fff);
    min-width: 0;
    text-align: center;
  }
  .cell.empty {
    background: transparent;
    border-style: dashed;
  }
  .badge {
    width: 20px;
    height: 18px;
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
    opacity: 0.6;
  }
  .dev,
  .sub {
    font-size: 11px;
    color: var(--muted, #637083);
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .val {
    font-size: 15px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
  }
  .bat {
    flex: 1;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--muted, #637083);
    font-variant-numeric: tabular-nums;
  }
  button {
    border: 1px solid var(--border, #d9dee8);
    border-radius: 6px;
    padding: 2px 8px;
    background: var(--panel);
    color: var(--text, #1f2933);
    font-size: 12px;
    cursor: pointer;
  }
  button:hover {
    border-color: var(--accent-2, #2f6fde);
    color: var(--accent-2, #2f6fde);
  }
  .err {
    font-size: 12px;
    color: var(--err-text);
    background: var(--err-bg);
    border-radius: 6px;
    padding: 4px 6px;
  }
  .wait {
    font-size: 12px;
    color: var(--muted, #637083);
  }
</style>
