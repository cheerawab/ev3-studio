<script lang="ts">
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { docState } from '../lib/doc.svelte';
  import { sim } from '../lib/sim/controller.svelte';
  import { platform } from '../lib/platform';
  import { brickState } from '../lib/platform/brickState.svelte';
  import * as act from '../lib/actions.svelte';
  import type { EditorMode } from '../lib/types';
  import FilePlus from '@lucide/svelte/icons/file-plus';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Save from '@lucide/svelte/icons/save';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Blocks from '@lucide/svelte/icons/blocks';
  import Code from '@lucide/svelte/icons/code';
  import Columns2 from '@lucide/svelte/icons/columns-2';
  import Package from '@lucide/svelte/icons/package';
  import Palette from '@lucide/svelte/icons/palette';
  import { openPad } from '../lib/pad.svelte';
  import { openMelody } from '../lib/melody.svelte';
  import Music from '@lucide/svelte/icons/music';
  import Binary from '@lucide/svelte/icons/binary';
  import CardSim from '@lucide/svelte/icons/card-sim';
  import Plug from '@lucide/svelte/icons/plug';
  import PlugZap from '@lucide/svelte/icons/plug-zap';
  import Download from '@lucide/svelte/icons/download';
  import HardDriveDownload from '@lucide/svelte/icons/hard-drive-download';
  import Play from '@lucide/svelte/icons/play';
  import Square from '@lucide/svelte/icons/square';
  import Settings from '@lucide/svelte/icons/settings';

  // re-evaluate labels when the language changes
  const tr = (k: string) => (app.lang, t(k));
  const desktop = $derived(platform.brick !== null && (app.desktop || !platform.desktop));
  const running = $derived(sim.status === 'running');
  const modes: EditorMode[] = ['blocks', 'text', 'split'];
  const MODE_ICON: Record<EditorMode, typeof Blocks> = { blocks: Blocks, text: Code, split: Columns2 };
  /** toolbar icon size (px) */
  const S = 16;
</script>

<header class="toolbar" role="toolbar">
  <div class="brand" title="EV3 Studio">
    <img src="/icon.svg" alt="" width="26" height="26" />
    <span class="name">EV3 Studio</span>
  </div>

  <div class="group">
    <button class="mini" onclick={act.newProgram} title={tr('tb.new_tip')} data-testid="tb-new"><FilePlus size={S} aria-hidden="true" />{tr('tb.new')}</button>
    <button class="mini" onclick={act.openFile} title={tr('tb.open_tip')} data-testid="tb-open"><FolderOpen size={S} aria-hidden="true" />{tr('tb.open')}</button>
    <button class="mini" onclick={() => act.save(false)} title={tr('tb.save_tip')} data-testid="tb-save"><Save size={S} aria-hidden="true" />{tr('tb.save')}</button>
  </div>

  <div class="group">
    <button onclick={act.undo} disabled={!docState.canUndo} title={tr('tb.undo_tip')} data-testid="tb-undo" aria-label={tr('tb.undo')}><Undo2 size={S} aria-hidden="true" /></button>
    <button onclick={act.redo} disabled={!docState.canRedo} title={tr('tb.redo_tip')} data-testid="tb-redo" aria-label={tr('tb.redo')}><Redo2 size={S} aria-hidden="true" /></button>
  </div>

  <div class="modes" role="tablist" title={tr('mode.tip')}>
    {#each modes as m (m)}
      {@const ModeIcon = MODE_ICON[m]}
      <button role="tab" aria-selected={app.mode === m} class:active={app.mode === m} onclick={() => act.setMode(m)} data-testid={`mode-${m}`}>
        <ModeIcon size={S} aria-hidden="true" />{tr(`mode.${m}`)}
      </button>
    {/each}
  </div>

  <div class="spacer"></div>

  <div class="group">
    <button class="mini" onclick={() => openPad()} title={tr('tb.pad_tip')} data-testid="tb-pad"><Palette size={S} aria-hidden="true" />{tr('tb.pad')}</button>
    <button class="mini" onclick={() => openMelody()} title={tr('tb.melody_tip')} data-testid="tb-melody"><Music size={S} aria-hidden="true" />{tr('tb.melody')}</button>
  </div>

  <div class="group">
    <button class="mini" onclick={act.exportEv3} title={tr('tb.export_tip')} data-testid="tb-export"><Package size={S} aria-hidden="true" />{tr('tb.export')}</button>
    <button class="mini" onclick={act.compileRbf} title={tr('tb.compile_tip')} data-testid="tb-compile"><Binary size={S} aria-hidden="true" />{tr('tb.compile')}</button>
    <button class="mini" onclick={act.saveToSd} title={tr('tb.sd_tip')} data-testid="tb-sd"><CardSim size={S} aria-hidden="true" />{tr('tb.sd')}</button>
  </div>

  <div class="group">
    <button onclick={act.connectBrick} class:dim={!desktop} title={desktop ? tr('tb.connect_tip') : tr('tb.desktop_only')} data-testid="tb-connect">
      {#if brickState.connected}<PlugZap class="connected" size={S} aria-hidden="true" />{:else}<Plug size={S} aria-hidden="true" />{/if}{brickState.connected ? brickState.name || tr('tb.connect') : tr('tb.connect')}
    </button>
    <button onclick={act.downloadAndRun} class:dim={!desktop} title={desktop ? tr('tb.download_tip') : tr('tb.desktop_only')} data-testid="tb-download">
      <Download size={S} aria-hidden="true" />{tr('tb.download')}
    </button>
    <button class="mini" onclick={act.downloadOnly} class:dim={!desktop} title={desktop ? tr('tb.download_only_tip') : tr('tb.desktop_only')} data-testid="tb-download-only">
      <HardDriveDownload size={S} aria-hidden="true" />{tr('tb.download_only')}
    </button>
  </div>

  <div class="group run">
    {#if running}
      <button class="stop" onclick={act.stopSim} title={tr('tb.stop_tip')} data-testid="tb-stop"><Square size={S} fill="currentColor" aria-hidden="true" />{tr('tb.stop')}</button>
    {:else}
      <button class="go" onclick={act.simulate} title={tr('tb.run_tip')} data-testid="tb-run"><Play size={S} fill="currentColor" aria-hidden="true" />{tr('tb.run')}</button>
    {/if}
  </div>

  <button class="icon" onclick={() => (act.ui.settingsOpen = true)} title={tr('tb.settings_tip')} aria-label={tr('tb.settings')} data-testid="tb-settings"><Settings size={S} aria-hidden="true" /></button>
</header>

<style>
  .toolbar {
    display: flex; align-items: center; gap: 8px; padding: 6px 10px; background: var(--toolbar-bg); color: #fff;
    flex-wrap: wrap; row-gap: 6px; user-select: none;
  }
  .brand { display: flex; align-items: center; gap: 6px; font-weight: 700; margin-right: 4px; }
  .name { font-size: 15px; letter-spacing: 0.3px; }
  .group { display: flex; gap: 4px; }
  .spacer { flex: 1; }
  button {
    display: inline-flex; align-items: center; gap: 4px; border: 0; border-radius: 6px; padding: 6px 8px;
    background: var(--toolbar-btn); color: #fff; cursor: pointer; font-size: 13px; white-space: nowrap;
  }
  button:hover:not(:disabled) { background: var(--toolbar-btn-hover); }
  button:disabled { opacity: 0.4; cursor: default; }
  button.dim { opacity: 0.6; }
  button :global(svg) { flex: none; }
  button :global(svg.connected) { color: #7ee2a0; }
  .modes { display: flex; background: var(--toolbar-btn); border-radius: 8px; padding: 2px; }
  .modes button { background: transparent; padding: 5px 12px; }
  .modes button.active { background: var(--accent); color: #1f2933; font-weight: 700; }
  .go { background: #2b9348; font-weight: 700; padding: 6px 14px; }
  .go:hover:not(:disabled) { background: #33a853; }
  .stop { background: #d62828; font-weight: 700; padding: 6px 14px; }
  .stop:hover:not(:disabled) { background: #e5383b; }
  .icon { padding: 6px 8px; }
  @media (max-width: 1560px) { .name { display: none; } }
  /* phone: the less used buttons show their icon only (the text stays for screen readers) */
  @media (max-width: 760px) {
    .toolbar { gap: 6px; padding: 6px; }
    .brand, .spacer { display: none; }
    button { min-height: 38px; }
    .group button { padding: 6px 10px; }
    .group button.mini { font-size: 0; gap: 0; padding: 6px 11px; }
    .modes button { padding: 5px 9px; }
    /* three rows: file, undo, pad, settings | view, export | brick, run */
    .modes, .group:has([data-testid='tb-export']) { order: 1; }
    .group:has([data-testid='tb-connect']), .group.run { order: 2; }
    [data-testid='tb-connect'] { max-width: 116px; overflow: hidden; }
  }
</style>
