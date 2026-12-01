<script lang="ts">
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { docState } from '../lib/doc.svelte';
  import { sim } from '../lib/sim/controller.svelte';
  import { platform } from '../lib/platform';
  import { brickState } from '../lib/platform/brickState.svelte';
  import * as act from '../lib/actions.svelte';
  import type { EditorMode } from '../lib/types';

  // re-evaluate labels when the language changes
  const tr = (k: string) => (app.lang, t(k));
  const desktop = $derived(app.desktop && platform.brick !== null);
  const running = $derived(sim.status === 'running');
  const modes: EditorMode[] = ['blocks', 'text', 'split'];
</script>

<header class="toolbar" role="toolbar">
  <div class="brand" title="EV3 Studio">
    <img src="/icon.svg" alt="" width="26" height="26" />
    <span class="name">EV3 Studio</span>
  </div>

  <div class="group">
    <button onclick={act.newProgram} title={tr('tb.new_tip')} data-testid="tb-new"><span class="ic">📄</span>{tr('tb.new')}</button>
    <button onclick={act.openFile} title={tr('tb.open_tip')} data-testid="tb-open"><span class="ic">📂</span>{tr('tb.open')}</button>
    <button onclick={() => act.save(false)} title={tr('tb.save_tip')} data-testid="tb-save"><span class="ic">💾</span>{tr('tb.save')}</button>
    <button onclick={() => (act.ui.examplesOpen = true)} title={tr('tb.examples_tip')} data-testid="tb-examples"><span class="ic">⭐</span>{tr('tb.examples')}</button>
  </div>

  <div class="group">
    <button onclick={act.undo} disabled={!docState.canUndo} title={tr('tb.undo_tip')} data-testid="tb-undo" aria-label={tr('tb.undo')}>↶</button>
    <button onclick={act.redo} disabled={!docState.canRedo} title={tr('tb.redo_tip')} data-testid="tb-redo" aria-label={tr('tb.redo')}>↷</button>
  </div>

  <div class="modes" role="tablist" title={tr('mode.tip')}>
    {#each modes as m (m)}
      <button role="tab" aria-selected={app.mode === m} class:active={app.mode === m} onclick={() => act.setMode(m)} data-testid={`mode-${m}`}>
        {tr(`mode.${m}`)}
      </button>
    {/each}
  </div>

  <div class="spacer"></div>

  <div class="group">
    <button onclick={act.exportEv3} title={tr('tb.export_tip')} data-testid="tb-export"><span class="ic">📦</span>{tr('tb.export')}</button>
    <button onclick={act.compileRbf} title={tr('tb.compile_tip')} data-testid="tb-compile"><span class="ic">⚙️</span>{tr('tb.compile')}</button>
    <button onclick={act.saveToSd} title={tr('tb.sd_tip')} data-testid="tb-sd"><span class="ic">💳</span>{tr('tb.sd')}</button>
  </div>

  <div class="group">
    <button onclick={act.connectBrick} class:dim={!desktop} title={desktop ? tr('tb.connect_tip') : tr('tb.desktop_only')} data-testid="tb-connect">
      <span class="ic">{brickState.connected ? '🟢' : '🔌'}</span>{brickState.connected ? brickState.name || tr('tb.connect') : tr('tb.connect')}
    </button>
    <button onclick={act.downloadAndRun} class:dim={!desktop} title={desktop ? tr('tb.download_tip') : tr('tb.desktop_only')} data-testid="tb-download">
      <span class="ic">⬇️</span>{tr('tb.download')}
    </button>
  </div>

  <div class="group run">
    {#if running}
      <button class="stop" onclick={act.stopSim} title={tr('tb.stop_tip')} data-testid="tb-stop">■ {tr('tb.stop')}</button>
    {:else}
      <button class="go" onclick={act.simulate} title={tr('tb.run_tip')} data-testid="tb-run">▶ {tr('tb.run')}</button>
    {/if}
  </div>

  <button class="icon" onclick={() => (act.ui.settingsOpen = true)} title={tr('tb.settings_tip')} aria-label={tr('tb.settings')} data-testid="tb-settings">⚙</button>
</header>

<style>
  .toolbar {
    display: flex; align-items: center; gap: 8px; padding: 6px 10px; background: #2f3a4a; color: #fff;
    flex-wrap: wrap; row-gap: 6px; user-select: none;
  }
  .brand { display: flex; align-items: center; gap: 6px; font-weight: 700; margin-right: 4px; }
  .name { font-size: 15px; letter-spacing: 0.3px; }
  .group { display: flex; gap: 4px; }
  .spacer { flex: 1; }
  button {
    display: inline-flex; align-items: center; gap: 4px; border: 0; border-radius: 6px; padding: 6px 8px;
    background: #435066; color: #fff; cursor: pointer; font-size: 13px; white-space: nowrap;
  }
  button:hover:not(:disabled) { background: #56647d; }
  button:disabled { opacity: 0.4; cursor: default; }
  button.dim { opacity: 0.6; }
  .ic { font-size: 14px; }
  .modes { display: flex; background: #435066; border-radius: 8px; padding: 2px; }
  .modes button { background: transparent; padding: 5px 12px; }
  .modes button.active { background: var(--accent); color: #1f2933; font-weight: 700; }
  .go { background: #2b9348; font-weight: 700; padding: 6px 14px; }
  .go:hover:not(:disabled) { background: #33a853; }
  .stop { background: #d62828; font-weight: 700; padding: 6px 14px; }
  .stop:hover:not(:disabled) { background: #e5383b; }
  .icon { font-size: 17px; padding: 4px 9px; }
  @media (max-width: 1560px) { .name { display: none; } }
</style>
