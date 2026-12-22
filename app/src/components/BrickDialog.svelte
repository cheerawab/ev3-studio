<script lang="ts">
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { platform } from '../lib/platform';
  import { brickState } from '../lib/platform/brickState.svelte';
  import type { BrickInfo } from '../lib/platform/types';
  import { auto, connectIfOnly, setAutoConnect } from '../lib/platform/autoConnect.svelte';
  import Usb from '@lucide/svelte/icons/usb';
  import Wifi from '@lucide/svelte/icons/wifi';
  import Bluetooth from '@lucide/svelte/icons/bluetooth';
  import X from '@lucide/svelte/icons/x';
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import Square from '@lucide/svelte/icons/square';
  import Search from '@lucide/svelte/icons/search';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import OctagonX from '@lucide/svelte/icons/octagon-x';

  let { open, onClose }: { open: boolean; onClose: () => void } = $props();
  const tr = (k: string, a?: Record<string, string | number>) => (app.lang, t(k, a));

  /** web version: what the browser can ask for */
  const ask = $derived(open ? platform.brick?.ask : undefined);
  let scanning = $state(false);
  let busy = $state('');
  let error = $state('');
  let found = $state<BrickInfo[]>([]);
  let scanned = $state(false);
  let serialPath = $state('');
  /** the user pressed Disconnect: the next search only lists */
  let leftByHand = false;

  const KIND_ICON: Record<BrickInfo['kind'], typeof Usb> = { usb: Usb, wifi: Wifi, serial: Bluetooth };

  async function scan() {
    const b = platform.brick;
    if (!b) return;
    scanning = true;
    error = '';
    try {
      found = await b.scan();
      // exactly one EV3: no need to ask (not right after the user disconnected by hand)
      if (!leftByHand && !brickState.connected) await connectIfOnly(b, found);
      leftByHand = false;
    } catch (e) {
      error = (e as Error).message;
    } finally {
      scanning = false;
      scanned = true;
    }
  }

  /** web version: the browser shows its own list of devices, then connect to the chosen one */
  async function choose(kind: 'usb' | 'serial') {
    const b = platform.brick;
    if (!b?.request) return;
    error = '';
    try {
      const info = await b.request(kind);
      if (info) await connect(info);
      found = await b.scan();
    } catch (e) {
      error = (e as Error).message;
    }
  }

  async function connect(info: BrickInfo) {
    const b = platform.brick;
    if (!b) return;
    busy = info.id;
    error = '';
    try {
      await b.connect(info);
    } catch (e) {
      error = (e as Error).message;
    } finally {
      busy = '';
    }
  }

  async function disconnect() {
    error = '';
    try {
      leftByHand = true;
      await platform.brick?.disconnect();
    } catch (e) {
      error = (e as Error).message;
    }
  }

  async function stopProgram() {
    error = '';
    try {
      await platform.brick?.stop();
    } catch (e) {
      error = (e as Error).message;
    }
  }

  $effect(() => {
    if (open && !scanned && !brickState.connected) void scan();
  });

  function onKey(e: KeyboardEvent) {
    if (open && e.key === 'Escape') onClose();
  }
</script>

<svelte:window onkeydown={onKey} />
{#if open}
  <div class="overlay" role="presentation" onclick={(e) => e.target === e.currentTarget && onClose()}>
    <div class="dialog" role="dialog" aria-modal="true" aria-label={tr('desktop.brick_title')} data-testid="brick-dialog">
      <header>
        <h2>{tr('desktop.brick_title')}</h2>
        <button class="x" onclick={onClose} aria-label={tr('desktop.close')} title={tr('desktop.close')}><X size={16} aria-hidden="true" /></button>
      </header>

      {#if brickState.connected}
        <div class="connected">
          <div class="big"><CircleCheck class="ok" size={18} aria-hidden="true" />{tr('desktop.connected', { name: brickState.name })}</div>
          <div class="muted">
            {#if brickState.firmware}{tr('desktop.firmware', { fw: brickState.firmware })} · {/if}{tr('desktop.battery', { pct: brickState.battery })}
          </div>
          <div class="row">
            <button onclick={stopProgram}><Square size={14} fill="currentColor" aria-hidden="true" />{tr('desktop.stop_program')}</button>
            <button onclick={disconnect}>{tr('desktop.disconnect')}</button>
          </div>
        </div>
      {:else}
        <div class="row">
          {#if ask}
            {#each ask as kind (kind)}
              {@const AskIcon = KIND_ICON[kind]}
              <button class="primary" onclick={() => choose(kind)} disabled={!!busy} data-testid={`brick-ask-${kind}`}><AskIcon size={14} aria-hidden="true" />{tr(`web.ask_${kind}`)}</button>
            {/each}
            {#if busy}<span class="muted">{tr('desktop.connecting')}</span>{/if}
          {:else}
            <button class="primary" onclick={scan} disabled={scanning}><Search size={14} aria-hidden="true" />{tr('desktop.scan')}</button>
            {#if scanning}<span class="muted">{tr('desktop.scanning')}</span>{/if}
          {/if}
        </div>
        {#if found.length}
          <ul class="list">
            {#each found as b (b.kind + b.id)}
              {@const KindIcon = KIND_ICON[b.kind]}
              <li>
                <span class="kind"><KindIcon size={14} aria-hidden="true" />{tr(`desktop.kind_${b.kind}`)}</span>
                <span class="name">{b.name}</span>
                {#if b.detail}<span class="muted small">{b.detail}</span>{/if}
                <button class="primary" disabled={!!busy} onclick={() => connect(b)}>
                  {busy === b.id ? tr('desktop.connecting') : tr('desktop.connect')}
                </button>
              </li>
            {/each}
          </ul>
        {:else if scanned && !scanning && !ask}
          <p class="muted">{tr('desktop.none_found')}</p>
        {/if}
        {#if !ask}
        <div class="serial">
          <label for="serial-path">{tr('desktop.serial_path')}</label>
          <input id="serial-path" bind:value={serialPath} placeholder={tr('desktop.serial_placeholder')} />
          <button disabled={!serialPath.trim() || !!busy} onclick={() => connect({ kind: 'serial', id: serialPath.trim(), name: serialPath.trim() })}>
            {tr('desktop.connect')}
          </button>
        </div>
        {/if}
        {#if !ask || ask.includes('usb')}<label class="auto"><input type="checkbox" checked={auto.on} onchange={(e) => setAutoConnect(e.currentTarget.checked)} data-testid="auto-connect" /> {tr(ask ? 'web.auto_connect' : 'desktop.auto_connect')}</label>{/if}
        <ul class="hints">
          {#if !ask || ask.includes('usb')}<li>{tr('desktop.hint_usb')}</li>{/if}
          {#if ask}
            {#if ask.includes('serial')}<li>{tr('web.hint_bt')}</li>{/if}
            <li>{tr('web.hint_wifi')}</li>
          {:else}
            <li>{tr('desktop.hint_wifi')}</li>
            <li>{tr('desktop.hint_bt')}</li>
          {/if}
        </ul>
      {/if}
      {#each brickState.warnings as w, i (i)}<p class="warn"><TriangleAlert size={14} aria-hidden="true" />{w}</p>{/each}
      {#if error}<p class="error"><OctagonX size={14} aria-hidden="true" />{error}</p>{/if}
    </div>
  </div>
{/if}

<style>
  .overlay { position: fixed; inset: 0; background: rgba(20, 28, 40, 0.45); display: grid; place-items: center; z-index: 120; }
  .dialog { background: var(--panel); color: var(--text); border-radius: 12px; padding: 16px 20px 20px; width: min(560px, 94vw); max-height: 90vh; overflow: auto; box-shadow: 0 12px 40px rgba(0,0,0,.25); }
  header { display: flex; align-items: center; margin-bottom: 10px; }
  .auto { display: flex; align-items: center; gap: 6px; font-size: 13px; margin-top: 10px; cursor: pointer; }
  h2 { margin: 0; font-size: 20px; flex: 1; }
  .x { border: 0; background: none; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; padding: 4px; min-height: 0; }
  .row { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; margin: 8px 0; }
  button { border: 1px solid var(--border); border-radius: 8px; padding: 7px 14px; background: var(--panel-2); color: var(--text); cursor: pointer; font-size: 14px; min-height: 36px;
    display: inline-flex; align-items: center; gap: 6px; }
  button.primary { background: var(--accent); border-color: var(--accent); font-weight: 700; }
  button:disabled { opacity: 0.5; cursor: default; }
  .list { list-style: none; margin: 8px 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .list li { display: flex; align-items: center; gap: 10px; padding: 8px 10px; border: 1px solid var(--border); border-radius: 8px; }
  .kind { white-space: nowrap; font-size: 13px; display: inline-flex; align-items: center; gap: 4px; }
  .name { font-weight: 700; flex: 1; }
  .serial { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; margin-top: 12px; font-size: 13px; }
  .serial input { flex: 1; min-width: 160px; padding: 6px 8px; border: 1px solid var(--border); border-radius: 6px; font-size: 14px; }
  .hints { font-size: 12.5px; color: var(--text-2); padding-left: 18px; line-height: 1.55; margin: 12px 0 0; }
  .muted { color: var(--muted); font-size: 13px; }
  .small { font-size: 12px; }
  .connected .big { font-size: 17px; font-weight: 700; margin: 6px 0; display: flex; align-items: center; gap: 6px; }
  .big :global(svg.ok) { color: var(--ok); flex: none; }
  .error { color: var(--error); font-size: 14px; }
  .warn { color: var(--warn-text); font-size: 13px; }
  .error, .warn { display: flex; align-items: flex-start; gap: 6px; }
  .error :global(svg), .warn :global(svg) { flex: none; margin-top: 2px; }
</style>
