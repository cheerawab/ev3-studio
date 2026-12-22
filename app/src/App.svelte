<script lang="ts">
  import { installMacMenu, noteKeyAction, runAction } from './lib/macMenu.svelte';
  import { initUpdater } from './lib/updater.svelte';
  import { onMount, tick } from 'svelte';
  import Toolbar from './components/Toolbar.svelte';
  import BlocksEditor from './components/BlocksEditor.svelte';
  import TextEditor from './components/TextEditor.svelte';
  import Diagnostics from './components/Diagnostics.svelte';
  import StatusBar from './components/StatusBar.svelte';
  import Settings from './components/Settings.svelte';
  import DrawPad from './components/DrawPad.svelte';
  import MelodyEditor from './components/MelodyEditor.svelte';
  import { openPad } from './lib/pad.svelte';
  import { pictureHook } from './lib/blockly/fields';
  import Simulator from './components/Simulator.svelte';
  import BrickDialog from './components/BrickDialog.svelte';
  import { app } from './lib/state.svelte';
  import { core } from './lib/core';
  import { t, setLang } from './lib/i18n';
  import { initPlatform, isDesktop, platform } from './lib/platform';
  import {
    attachBlocks, attachText, onBlocksChange, onTextChange, loadProgram, restoreAutosave, persistAutosave, holdAutosave, perf, docState,
    resizeBlocks, onPortsChanged, undo, redo, blocksText, type BlocksEditorLike,
  } from './lib/doc.svelte';
  import * as act from './lib/actions.svelte';
  import { ui } from './lib/actions.svelte';
  import { isResetStateKey, sim } from './lib/sim/controller.svelte';
  import { installSimKeys } from './lib/sim/keys.svelte';
  import SidePanel from './components/SidePanel.svelte';
  import BrickPanel from './components/BrickPanel.svelte';
  import BlocksSearch from './components/BlocksSearch.svelte';
  import type { BlocksDoc } from './lib/types';
  import type { TextEditor as TextEditorClass } from './lib/editor/view';

  const tr = (k: string) => (app.lang, t(k));

  const textOptions = {
    onChange: (s: string) => onTextChange(s),
    onUndo: () => undo(),
    onRedo: () => redo(),
    fontSize: app.settings.editorFontSize,
    onFontSize: (px: number) => {
      app.settings.editorFontSize = px;
      act.saveSettingsSoon();
    },
  };
  let textEd: TextEditorClass | null = null;

  function blocksReady(ed: BlocksEditorLike) {
    attachBlocks(ed);
  }
  function textReady(ed: TextEditorClass) {
    textEd = ed;
    attachText(ed);
  }
  function blocksChanged(doc: BlocksDoc) {
    onBlocksChange(doc);
  }

  // Blockly needs a resize when its pane becomes visible or changes size.
  $effect(() => {
    void app.mode;
    tick().then(resizeBlocks);
  });

  // Ports edited in the port panel -> block defaults + autosave.
  $effect(() => {
    void JSON.stringify(app.ports);
    onPortsChanged();
  });

  /** a brick can be connected: the desktop app, or a browser with WebHID or Web Serial */
  const hasBrick = $derived(app.desktop || platform.brick !== null);

  function onKey(e: KeyboardEvent) {
    if (e.defaultPrevented) return;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    let id = '';
    if (mod && k === 'o') id = 'open';
    else if (mod && k === 's') id = e.shiftKey ? 'save_as' : 'save';
    else if (mod && k === 'e') id = 'export';
    else if (mod && k === 'b') id = 'compile';
    else if (mod && k === 'n') id = 'new'; // browsers keep Ctrl+N for a new window; Ctrl+Alt+N works there
    else if (isResetStateKey(e)) id = 'reset'; // Ctrl/Cmd+Shift+R (would reload a browser page)
    else if (mod && k === 'z' && !e.shiftKey) id = 'undo';
    else if (mod && ((k === 'z' && e.shiftKey) || k === 'y')) id = 'redo';
    else if (mod && !e.shiftKey && !e.altKey && (k === '1' || k === '2' || k === '3')) id = `mode:${['blocks', 'text', 'split'][Number(k) - 1]}`;
    else if (mod && k === ',') id = 'settings';
    else if (mod && !e.shiftKey && !e.altKey && k === 'f' && app.mode !== 'text') {
      // the text editor has its own search (it took the key already when it has the focus)
      e.preventDefault();
      ui.searchOpen = true;
      return;
    }
    else if (e.key === 'F5') id = e.shiftKey ? 'stop' : 'simulate';
    else if (e.key === 'F6') id = e.shiftKey ? 'download_only' : 'download';
    if (!id) return;
    e.preventDefault();
    noteKeyAction(id);
    runAction(id);
  }

  function onBeforeUnload(e: BeforeUnloadEvent) {
    persistAutosave(); // edits of the last 0.8 s
    if (app.dirty && app.desktop) {
      e.preventDefault();
    }
  }

  // Read the autosave now, during component setup: the editors mount (and may report an empty
  // program, which is persisted) before this component's onMount runs.
  const saved = restoreAutosave();

  onMount(() => {
    // a click on a picture block opens the drawing pad
    pictureHook.open = openPad;
    act.loadSettings();
    act.applyTheme();
    textEd?.setFontSize(app.settings.editorFontSize);
    setLang(app.lang);
    app.desktop = isDesktop;
    void initPlatform();
    if (isDesktop) {
      void installMacMenu();
      void initUpdater();
      void initPlatform().then(() => act.autoConnectAtStart());
    } else if (platform.brick) {
      void act.autoConnectAtStart(); // a brick this page was allowed to use before
    }
    if (saved) {
      // the card first: a large program takes seconds to become blocks
      // until it is loaded, the empty editors must not be saved over it
      holdAutosave(true);
      void act.withLoading(t('msg.loading', { name: saved.fileName }), () => {
        holdAutosave(false);
        loadProgram(saved.source, { fileName: saved.fileName, filePath: saved.filePath ?? null, layout: saved.layout, ports: saved.ports });
        app.dirty = true; // still not saved to a file
        persistAutosave();
        app.status = t('msg.restored');
      });
    } else {
      loadProgram('', { fileName: t('file.untitled') + '.ev3s' });
    }
    const removeKeys = installSimKeys(sim, () => app.ports);
    perf.startMs = performance.now();
    (window as unknown as Record<string, unknown>).__ev3perf = perf;
    // test hook (Playwright): current text and the text the block workspace converts to
    (window as unknown as Record<string, unknown>).__ev3test = { source: () => app.source, blocksText, mode: () => app.mode, format: (s: string) => core.format(s, 'en').text ?? null };
    return removeKeys;
  });
</script>

<svelte:window onkeydown={onKey} onbeforeunload={onBeforeUnload} />

<div class="app">
  <Toolbar />
  <div class="body" class:side={ui.phonePage === 'side'}>
    <div class="center">
      <div class="editors mode-{app.mode}">
        <div class="pane blocks" data-testid="blocks-pane">
          <BlocksEditor onReady={blocksReady} onChange={blocksChanged} onUndo={undo} onRedo={redo} />
          <BlocksSearch />
          {#if docState.textBroken && app.mode === 'split'}
            <div class="stale">{tr('msg.blocks_broken')}</div>
          {/if}
        </div>
        <div class="pane text" data-testid="text-pane">
          <TextEditor text={app.source} options={textOptions} onReady={textReady} />
        </div>
      </div>
      <Diagnostics />
    </div>
    <aside class="right" aria-label="simulator">
      <Simulator />
      <SidePanel brick={hasBrick} />
    </aside>
  </div>
  <nav class="phone" aria-label={tr('phone.nav')}>
    <button class:on={ui.phonePage === 'edit'} aria-pressed={ui.phonePage === 'edit'} onclick={() => (ui.phonePage = 'edit')} data-testid="phone-edit">{tr('phone.edit')}</button>
    <button class:on={ui.phonePage === 'side'} aria-pressed={ui.phonePage === 'side'} onclick={() => (ui.phonePage = 'side')} data-testid="phone-side">{tr('phone.side')}</button>
  </nav>
  <StatusBar />
</div>

{#if ui.settingsOpen}<Settings />{/if}
<DrawPad />
<MelodyEditor />
{#if hasBrick}<BrickPanel open={ui.brickPanel} onClose={() => (ui.brickPanel = false)} />{/if}
{#if hasBrick}<BrickDialog open={ui.brickOpen} onClose={() => (ui.brickOpen = false)} />{/if}
{#if ui.loading}
  <div class="loading" role="status" aria-live="polite" data-testid="loading">
    <div class="card"><span class="spin" aria-hidden="true"></span>{ui.loading}</div>
  </div>
{/if}
{#if ui.toast}
  <div class="toast {ui.toast.kind}" role="status" data-testid="toast">{ui.toast.text}</div>
{/if}

<style>
  .app { display: flex; flex-direction: column; height: 100%; }
  .body { flex: 1; display: grid; grid-template-columns: minmax(0, 1fr) 380px; min-height: 0; }
  .center { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .editors { flex: 1; display: grid; min-height: 0; }
  .editors.mode-blocks { grid-template-columns: 1fr; }
  .editors.mode-text { grid-template-columns: 1fr; }
  .editors.mode-split { grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); }
  .editors.mode-blocks .text, .editors.mode-text .blocks { display: none; }
  .pane { position: relative; min-width: 0; min-height: 0; overflow: hidden; }
  .pane.text { border-left: 1px solid var(--border); }
  .stale { position: absolute; left: 50%; top: 10px; transform: translateX(-50%); background: #fff3cd; border: 1px solid #e8a317;
    padding: 6px 12px; border-radius: 6px; font-size: 13px; z-index: 5; pointer-events: none; }
  .right { overflow: auto; border-left: 1px solid var(--border); background: var(--panel); }
  .toast { position: fixed; left: 50%; bottom: 36px; transform: translateX(-50%); padding: 10px 16px; border-radius: 8px;
    background: #2f3a4a; color: #fff; font-size: 14px; box-shadow: 0 6px 20px rgba(0,0,0,.25); z-index: 200; max-width: 80vw; }
  .loading { position: fixed; inset: 0; display: grid; place-items: center; background: rgba(20, 28, 40, 0.35); z-index: 300; cursor: progress; }
  .loading .card { display: flex; align-items: center; gap: 12px; padding: 16px 22px; border-radius: 12px; background: var(--panel); color: var(--text);
    font-size: 15px; box-shadow: 0 12px 40px rgba(0,0,0,.3); max-width: 80vw; }
  .spin { width: 20px; height: 20px; flex: none; border-radius: 50%; border: 3px solid var(--border); border-top-color: var(--accent, #ff9f1a); animation: spin 0.8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .toast.ok { background: #2b7a3f; }
  .toast.error { background: #c0262a; }
  .phone { display: none; }
  @media (max-width: 1100px) {
    .body { grid-template-columns: minmax(0, 1fr) 320px; }
  }
  /* phone: one thing at a time, chosen at the bottom */
  @media (max-width: 760px) {
    .app { height: 100dvh; }
    .body { grid-template-columns: minmax(0, 1fr); }
    .body:not(.side) .right, .body.side .center { display: none; }
    .right { border-left: 0; }
    .editors.mode-split { grid-template-columns: minmax(0, 1fr); grid-template-rows: minmax(0, 3fr) minmax(0, 2fr); }
    .toast { bottom: 92px; width: max-content; }
    .phone { display: grid; grid-template-columns: 1fr 1fr; border-top: 1px solid var(--border); background: var(--panel); }
    .phone button { border: 0; border-top: 3px solid transparent; background: none; color: var(--text); font: inherit; font-size: 15px; min-height: 46px; cursor: pointer; }
    .phone button.on { border-top-color: var(--accent); font-weight: 700; }
  }
</style>
