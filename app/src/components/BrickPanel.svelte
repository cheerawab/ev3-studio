<script lang="ts">
  // Everything else that can be read from the connected brick, in one dialog: system facts, the
  // running program's variables, sensor modes, the files, and an attempt at the screen.
  import { onDestroy } from 'svelte';
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { platform } from '../lib/platform';
  import { brickState } from '../lib/platform/brickState.svelte';
  import { live, deviceName, present } from '../lib/platform/brickLive.svelte';
  import { brickProgram, decodeVariables, variableRange, showNumber, showList, SENSOR_MODES, type VarValue } from '../lib/platform/brickProgram.svelte';
  import type { BrickFile, BrickList, BrickSystemInfo } from '../lib/platform/types';
  import { askConfirm } from '../lib/dialog';
  import { lcdToRgba, LCD_H, LCD_W } from '../lib/sim/lcd';
  import { SENSOR_PORTS } from '../lib/types';
  import X from '@lucide/svelte/icons/x';
  import Folder from '@lucide/svelte/icons/folder';
  import FileIcon from '@lucide/svelte/icons/file';
  import Play from '@lucide/svelte/icons/play';
  import Download from '@lucide/svelte/icons/download';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import CornerLeftUp from '@lucide/svelte/icons/corner-left-up';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';

  let { open, onClose }: { open: boolean; onClose: () => void } = $props();
  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);

  type Tab = 'system' | 'vars' | 'modes' | 'files' | 'screen';
  const TABS: Tab[] = ['system', 'vars', 'modes', 'files', 'screen'];
  let tab = $state<Tab>('system');
  let error = $state('');

  let info = $state<BrickSystemInfo | null>(null);
  let vars = $state<{ name: string; ty: string; value: VarValue }[] | null>(null);
  /** lists of the running program by handle (null = the brick has no such list) */
  let lists = $state<Record<number, BrickList | null>>({});
  const ROOT = '../prjs';
  let dir = $state(ROOT);
  let files = $state<BrickFile[] | null>(null);
  let screenState = $state<'idle' | 'ok' | 'none'>('idle');
  let canvas = $state<HTMLCanvasElement>();

  let timer: ReturnType<typeof setTimeout> | undefined;
  let turn = 0;

  const running = $derived(live.data?.state?.running ?? false);

  async function step(my: number): Promise<number> {
    const b = platform.brick;
    if (!b || !brickState.connected) return 0;
    if (tab === 'system') {
      info = await b.info();
      return 3000;
    }
    if (tab === 'vars') {
      const [lo, len] = variableRange(brickProgram.globals);
      if (!brickProgram.path || len === 0 || !running) {
        vars = null;
        return 700;
      }
      const bytes = await b.globals(lo, len);
      if (my !== turn) return 0;
      const decoded = bytes ? decodeVariables(brickProgram.globals, bytes, lo) : null;
      const handles = [...new Set((decoded ?? []).flatMap((v) => (v.value && typeof v.value === 'object' ? [v.value.handle] : [])))];
      const got = handles.length ? await b.lists(handles) : [];
      if (my !== turn) return 0;
      if (got) lists = Object.fromEntries(handles.map((h, i) => [h, got[i] ?? null]));
      vars = decoded;
      return 400;
    }
    if (tab === 'screen') {
      const s = await b.screen();
      if (my !== turn) return 0;
      screenState = s ? 'ok' : 'none';
      if (s && canvas) {
        const ctx = canvas.getContext('2d');
        if (ctx) {
          const img = ctx.createImageData(LCD_W * 2, LCD_H * 2);
          lcdToRgba(s, 2, img.data);
          ctx.putImageData(img, 0, 0);
        }
      }
      // a brick that does not give its screen out is not asked again and again
      return s ? 500 : 0;
    }
    return 0;
  }

  function loop() {
    clearTimeout(timer);
    const my = ++turn;
    const run = async () => {
      let wait = 0;
      try {
        wait = await step(my);
        if (my === turn) error = '';
      } catch (e) {
        if (my === turn) error = (e as Error).message;
        wait = 2000;
      }
      if (my === turn && wait > 0 && open) timer = setTimeout(run, wait);
    };
    void run();
  }

  async function list() {
    files = null;
    error = '';
    try {
      const l = await platform.brick!.files(dir);
      files = l.sort((a, b) => Number(b.is_dir) - Number(a.is_dir) || a.name.localeCompare(b.name));
    } catch (e) {
      files = [];
      error = (e as Error).message;
    }
  }

  $effect(() => {
    void [tab, open, brickState.connected, running];
    if (!open) {
      clearTimeout(timer);
      turn++;
      return;
    }
    if (tab === 'files') {
      void dir;
      void list();
    } else {
      loop();
    }
  });
  onDestroy(() => clearTimeout(timer));

  const up = () => (dir = dir.slice(0, dir.lastIndexOf('/')));
  const pathOf = (f: BrickFile) => `${dir}/${f.name}`;
  let busy = $state('');

  async function act(name: string, f: () => Promise<unknown>, after?: () => void) {
    busy = name;
    error = '';
    try {
      await f();
      after?.();
    } catch (e) {
      error = (e as Error).message;
    } finally {
      busy = '';
    }
  }
  const run = (f: BrickFile) => act(f.name, () => platform.brick!.runPath(pathOf(f)));
  const save = (f: BrickFile) =>
    act(f.name, async () => {
      const bytes = await platform.brick!.fileRead(pathOf(f));
      await platform.saveBinary(f.name, bytes, 'rbf');
    });
  async function remove(f: BrickFile) {
    if (!(await askConfirm(tr('panel.delete_ask', { name: f.name })))) return;
    await act(f.name, () => platform.brick!.fileDelete(pathOf(f)), () => void list());
  }
  const setMode = (port: number, mode: number) => act(`mode${port}`, () => platform.brick!.sensorMode(port, mode));

  const kb = (v: number) => (v >= 1024 ? `${(v / 1024).toFixed(1)} MB` : `${v} KB`);
  const size = (v: number) => (v >= 1024 ? `${(v / 1024).toFixed(1)} KB` : `${v} B`);
  function show(v: VarValue): string {
    if (v === null) return tr('panel.list_value');
    if (typeof v === 'object') {
      const l = lists[v.handle];
      return l ? showList(l) : tr('panel.list_value');
    }
    if (typeof v === 'number') return showNumber(v);
    if (typeof v === 'boolean') return tr(v ? 'panel.true' : 'panel.false');
    return `"${v}"`;
  }

  function onKey(e: KeyboardEvent) {
    if (open && e.key === 'Escape') onClose();
  }
</script>

<svelte:window onkeydown={onKey} />
{#if open}
  <div class="overlay" role="presentation" onclick={(e) => e.target === e.currentTarget && onClose()}>
    <div class="dialog" role="dialog" aria-modal="true" aria-label={tr('panel.title')} data-testid="brick-panel">
      <header>
        <h2>{tr('panel.title')} <span class="name">{brickState.name}</span></h2>
        <button class="x" onclick={onClose} aria-label={tr('desktop.close')} title={tr('desktop.close')}><X size={16} aria-hidden="true" /></button>
      </header>
      <div class="tabs" role="tablist">
        {#each TABS as k (k)}
          <button role="tab" aria-selected={tab === k} class:on={tab === k} onclick={() => (tab = k)} data-testid="panel-tab-{k}">{tr(`panel.tab.${k}`)}</button>
        {/each}
      </div>

      <div class="body">
        {#if !brickState.connected}
          <p class="muted">{tr('desktop.err.not_connected')}</p>
        {:else if tab === 'system'}
          {#if info}
            <dl data-testid="panel-info">
              <dt>{tr('panel.firmware')}</dt><dd>{brickState.firmware} ({info.firmware_build})</dd>
              <dt>{tr('panel.hardware')}</dt><dd>{info.hardware}</dd>
              <dt>{tr('panel.os')}</dt><dd>{info.os}</dd>
              <dt>{tr('panel.battery')}</dt><dd>{live.data ? `${live.data.battery.level_percent}% · ${live.data.battery.voltage.toFixed(2)} V · ` : ''}{(info.battery_current * 1000).toFixed(0)} mA</dd>
              <dt>{tr('panel.motor_current')}</dt><dd>{(info.motor_current * 1000).toFixed(0)} mA</dd>
              <dt>{tr('panel.battery_temp')}</dt><dd>+{info.battery_temp.toFixed(1)} °C</dd>
              <dt>{tr('panel.memory')}</dt><dd>{tr('panel.free_of', { free: kb(info.memory_free_kb), total: kb(info.memory_total_kb) })}</dd>
              <dt>{tr('panel.sd')}</dt><dd>{info.sd_present ? tr('panel.free_of', { free: kb(info.sd_free_kb), total: kb(info.sd_total_kb) }) : tr('panel.sd_none')}</dd>
              <dt>{tr('panel.volume')}</dt><dd>{info.volume}%</dd>
              <dt>{tr('panel.sleep')}</dt><dd>{info.sleep_minutes ? tr('panel.minutes', { n: info.sleep_minutes }) : tr('panel.never')}</dd>
              <dt>{tr('panel.program')}</dt><dd>{live.data?.state ? tr(running ? 'live.running' : 'live.stopped') : '-'}</dd>
            </dl>
          {:else if !error}
            <p class="muted">{tr('live.waiting')}</p>
          {/if}
        {:else if tab === 'vars'}
          <p class="help">{tr('panel.vars_help')}</p>
          {#if !brickProgram.path}
            <p class="muted">{tr('panel.vars_none')}</p>
          {:else if !running}
            <p class="muted">{tr('panel.vars_stopped', { name: brickProgram.name })}</p>
          {:else if vars}
            <table data-testid="panel-vars">
              <tbody>
                {#each vars as v (v.name)}
                  {@const l = v.value && typeof v.value === 'object' ? lists[v.value.handle] : undefined}
                  <tr><th>{v.name}</th><td class:dim={v.value === null || l === null}>{show(v.value)}</td><td class="muted small">{l ? tr('panel.items', { n: l.length }) : ''}</td></tr>
                {/each}
              </tbody>
            </table>
            {#if vars.length === 0}<p class="muted">{tr('panel.vars_empty')}</p>{/if}
          {:else}
            <p class="muted">{tr('live.waiting')}</p>
          {/if}
        {:else if tab === 'modes'}
          <p class="warn"><TriangleAlert size={14} aria-hidden="true" />{tr('panel.modes_warn')}</p>
          {#if live.data}
            <table data-testid="panel-modes">
              <tbody>
                {#each SENSOR_PORTS as port, i (port)}
                  {@const s = live.data.sensors[i]}
                  <tr>
                    <th>{port}</th>
                    <td>{deviceName(s.type, tr)}</td>
                    <td>
                      {#if present(s.type) && SENSOR_MODES[s.type]}
                        <select value={s.mode} disabled={!!busy} onchange={(e) => setMode(port, Number(e.currentTarget.value))} data-testid="panel-mode-{port}">
                          {#each SENSOR_MODES[s.type] as [m, key] (m)}<option value={m}>{m}: {key.includes('.') ? tr(key) : key}</option>{/each}
                          {#if !SENSOR_MODES[s.type].some(([m]) => m === s.mode)}<option value={s.mode}>{tr('live.mode', { n: s.mode })}</option>{/if}
                        </select>
                      {:else if present(s.type)}
                        {tr('live.mode', { n: s.mode })}
                      {/if}
                    </td>
                    <td class="num">{present(s.type) ? showNumber(s.value) : ''}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {/if}
        {:else if tab === 'files'}
          <div class="path">
            <button disabled={dir === ROOT} onclick={up} title={tr('panel.up')} aria-label={tr('panel.up')}><CornerLeftUp size={14} aria-hidden="true" /></button>
            <code>{dir}/</code>
          </div>
          {#if files === null}
            <p class="muted">{tr('live.waiting')}</p>
          {:else}
            <ul class="files" data-testid="panel-files">
              {#each files as f (f.name)}
                <li>
                  {#if f.is_dir}
                    <button class="entry" onclick={() => (dir = pathOf(f))}><Folder size={15} aria-hidden="true" />{f.name}</button>
                  {:else}
                    <span class="entry"><FileIcon size={15} aria-hidden="true" />{f.name}</span>
                    <span class="muted small">{size(f.size)}</span>
                    {#if f.name.endsWith('.rbf')}
                      <button disabled={!!busy} onclick={() => run(f)} title={tr('panel.run')} aria-label={tr('panel.run')}><Play size={13} fill="currentColor" aria-hidden="true" /></button>
                      <button disabled={!!busy} onclick={() => save(f)} title={tr('panel.save')} aria-label={tr('panel.save')}><Download size={13} aria-hidden="true" /></button>
                    {/if}
                    <button disabled={!!busy} onclick={() => remove(f)} title={tr('panel.delete')} aria-label={tr('panel.delete')}><Trash2 size={13} aria-hidden="true" /></button>
                  {/if}
                </li>
              {/each}
            </ul>
            {#if files.length === 0 && !error}<p class="muted">{tr('panel.empty')}</p>{/if}
          {/if}
        {:else if tab === 'screen'}
          <p class="help">{tr('panel.screen_help')}</p>
          <canvas bind:this={canvas} width={LCD_W * 2} height={LCD_H * 2} class:hidden={screenState !== 'ok'} data-testid="panel-screen"></canvas>
          {#if screenState === 'none'}
            <p class="muted" data-testid="panel-screen-none">{tr('panel.screen_none')}</p>
            <button onclick={loop}>{tr('panel.again')}</button>
          {:else if screenState === 'idle' && !error}
            <p class="muted">{tr('live.waiting')}</p>
          {/if}
        {/if}
        {#if error}<p class="error" role="alert">{error}</p>{/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .overlay { position: fixed; inset: 0; background: rgba(20, 28, 40, 0.45); display: grid; place-items: center; z-index: 120; }
  .dialog { background: var(--panel); color: var(--text); border-radius: 12px; padding: 16px 20px 18px; width: min(600px, 94vw); height: min(560px, 90vh); display: flex; flex-direction: column; box-shadow: 0 12px 40px rgba(0,0,0,.25); }
  header { display: flex; align-items: center; margin-bottom: 8px; }
  h2 { margin: 0; font-size: 20px; flex: 1; }
  .name { font-size: 13px; font-weight: 400; color: var(--muted); margin-left: 6px; }
  .x { border: 0; background: none; cursor: pointer; display: inline-flex; padding: 4px; color: inherit; }
  .tabs { display: flex; gap: 4px; border-bottom: 1px solid var(--border); }
  .tabs button { border: 1px solid transparent; border-bottom: 0; border-radius: 7px 7px 0 0; background: none; padding: 5px 12px; font: inherit; font-size: 13px; color: var(--muted); cursor: pointer; }
  .tabs button.on { border-color: var(--border); background: var(--panel-2); color: var(--text); font-weight: 600; margin-bottom: -1px; }
  .body { flex: 1; min-height: 0; overflow: auto; padding-top: 10px; font-size: 13px; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 6px 16px; margin: 0; }
  dt { color: var(--muted); }
  dd { margin: 0; font-variant-numeric: tabular-nums; user-select: text; -webkit-user-select: text; }
  table { border-collapse: collapse; width: 100%; }
  th { text-align: left; font-weight: 600; padding: 3px 12px 3px 0; white-space: nowrap; }
  td { padding: 3px 8px 3px 0; font-variant-numeric: tabular-nums; }
  td.num { text-align: right; }
  td.dim, .muted { color: var(--muted); }
  .small { font-size: 12px; white-space: nowrap; }
  .help { color: var(--text-2); margin: 0 0 8px; line-height: 1.5; }
  .warn { display: flex; gap: 6px; align-items: flex-start; margin: 0 0 8px; padding: 6px 8px; border-radius: 6px; background: var(--warn-bg); color: var(--warn-text); line-height: 1.4; }
  .warn :global(svg) { flex: none; margin-top: 2px; }
  .error { color: var(--err-text); background: var(--err-bg); border-radius: 6px; padding: 6px 8px; }
  .path { display: flex; align-items: center; gap: 8px; margin-bottom: 6px; }
  .files { list-style: none; margin: 0; padding: 0; }
  .files li { display: flex; align-items: center; gap: 6px; padding: 3px 0; border-bottom: 1px solid var(--border); }
  .entry { flex: 1; min-width: 0; display: inline-flex; align-items: center; gap: 6px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  button.entry { border: 0; background: none; padding: 2px 0; font: inherit; color: var(--accent-2); cursor: pointer; text-align: left; }
  .body button:not(.entry), select { border: 1px solid var(--border); border-radius: 6px; padding: 3px 7px; background: var(--panel-2); color: var(--text); font: inherit; font-size: 12px; cursor: pointer; display: inline-flex; align-items: center; }
  .body button:disabled { opacity: 0.5; cursor: default; }
  canvas { image-rendering: pixelated; border: 6px solid #30363d; border-radius: 6px; display: block; }
  canvas.hidden { display: none; }
</style>
