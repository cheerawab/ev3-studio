<script lang="ts">
  import { onMount } from 'svelte';
  import { BlocksEditor } from '../lib/blockly/editor';
  import { core } from '../lib/core';
  import { app } from '../lib/state.svelte';
  import type { BlocksDoc } from '../lib/types';

  let {
    onReady,
    onChange,
    onUndo,
    onRedo,
  }: { onReady: (ed: BlocksEditor) => void; onChange: (doc: BlocksDoc) => void; onUndo: () => void; onRedo: () => void } = $props();
  let host: HTMLDivElement;
  let editor: BlocksEditor | null = $state(null);
  $effect(() => {
    const dark = app.dark;
    editor?.setDark(dark);
  });

  onMount(() => {
    const ed = new BlocksEditor(host, {
      catalog: core.catalog(),
      lang: app.lang,
      ports: $state.snapshot(app.ports),
      onChange: (d) => onChange(d),
      onUndo: () => onUndo(),
      onRedo: () => onRedo(),
    });
    onReady(ed);
    editor = ed;
    // debugging / Playwright hook (like window.__ev3sim)
    (window as unknown as Record<string, unknown>).__ev3blocks = ed;
    const ro = new ResizeObserver(() => ed.resize());
    ro.observe(host);
    return () => {
      ro.disconnect();
      ed.dispose();
    };
  });
</script>

<div class="blocks-editor" bind:this={host} data-testid="blocks-editor"></div>

<style>
  .blocks-editor { position: absolute; inset: 0; }
</style>
