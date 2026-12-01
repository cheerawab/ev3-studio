<script lang="ts">
  import { onMount } from 'svelte';
  import { TextEditor, type TextEditorOptions } from '../lib/editor/view';

  let { text, options, onReady }: { text: string; options: TextEditorOptions; onReady: (ed: TextEditor) => void } = $props();
  let host: HTMLDivElement;

  onMount(() => {
    const ed = new TextEditor(host, text, options);
    onReady(ed);
    return () => ed.destroy();
  });
</script>

<div class="text-editor" bind:this={host}></div>

<style>
  .text-editor { height: 100%; overflow: hidden; }
</style>
