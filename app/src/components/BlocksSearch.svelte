<script lang="ts">
  // Search over the blocks: a button in the corner of the blocks pane, or Ctrl/Cmd+F. Typing lists
  // the blocks whose words contain the text; Enter walks through them (the view jumps there).
  import { tick } from 'svelte';
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { ui } from '../lib/actions.svelte';
  import { findBlocks, selectBlock } from '../lib/doc.svelte';
  import Search from '@lucide/svelte/icons/search';
  import ChevronUp from '@lucide/svelte/icons/chevron-up';
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import X from '@lucide/svelte/icons/x';

  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);
  let query = $state('');
  let hits = $state<string[]>([]);
  let at = $state(-1);
  let input = $state<HTMLInputElement>();
  let timer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    if (ui.searchOpen) {
      void tick().then(() => {
        input?.focus();
        input?.select();
      });
    }
  });

  function run(jump: boolean) {
    hits = findBlocks(query);
    at = hits.length ? 0 : -1;
    if (jump && at >= 0) selectBlock(hits[at]);
  }

  function onInput() {
    clearTimeout(timer);
    // a large program has thousands of blocks: not on every key
    timer = setTimeout(() => run(true), 200);
  }

  function step(d: number) {
    clearTimeout(timer);
    // the program may have changed since the last search
    const cur = at >= 0 ? hits[at] : null;
    hits = findBlocks(query);
    if (!hits.length) {
      at = -1;
      return;
    }
    const i = cur ? hits.indexOf(cur) : -1;
    at = (((i < 0 ? (d > 0 ? -1 : 0) : i) + d) % hits.length + hits.length) % hits.length;
    selectBlock(hits[at]);
  }

  function close() {
    clearTimeout(timer);
    ui.searchOpen = false;
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      step(e.shiftKey ? -1 : 1);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      close();
    }
    e.stopPropagation(); // typing here is not a shortcut of the program or the simulator
  }
</script>

{#if ui.searchOpen}
  <div class="bar" role="search" data-testid="blocks-search">
    <Search size={15} aria-hidden="true" />
    <input bind:this={input} bind:value={query} oninput={onInput} onkeydown={onKey} placeholder={tr('search.placeholder')} aria-label={tr('search.placeholder')} spellcheck="false" autocomplete="off" data-testid="blocks-search-input" />
    <span class="count" class:none={query.trim() !== '' && hits.length === 0} data-testid="blocks-search-count">
      {#if query.trim() === ''}{:else if hits.length === 0}{tr('search.none')}{:else}{tr('search.count', { i: at + 1, n: hits.length })}{/if}
    </span>
    <button onclick={() => step(-1)} disabled={hits.length === 0} title={tr('search.prev')} aria-label={tr('search.prev')}><ChevronUp size={15} aria-hidden="true" /></button>
    <button onclick={() => step(1)} disabled={hits.length === 0} title={tr('search.next')} aria-label={tr('search.next')} data-testid="blocks-search-next"><ChevronDown size={15} aria-hidden="true" /></button>
    <button onclick={close} title={tr('search.close')} aria-label={tr('search.close')}><X size={15} aria-hidden="true" /></button>
  </div>
{:else}
  <button class="open" onclick={() => (ui.searchOpen = true)} title={tr('search.open')} aria-label={tr('search.open')} data-testid="blocks-search-open"><Search size={16} aria-hidden="true" /></button>
{/if}

<style>
  .bar, .open { position: absolute; top: 10px; right: 28px; z-index: 6; background: var(--panel); color: var(--text); border: 1px solid var(--border); border-radius: 8px; box-shadow: 0 4px 14px rgba(0,0,0,.15); }
  .bar { display: flex; align-items: center; gap: 4px; padding: 5px 6px 5px 10px; width: min(420px, calc(100% - 56px)); }
  .open { display: inline-flex; padding: 7px; cursor: pointer; }
  input { flex: 1; min-width: 0; border: 0; outline: 0; background: none; color: inherit; font: inherit; font-size: 13px; padding: 3px 4px; }
  .count { font-size: 12px; color: var(--muted); white-space: nowrap; font-variant-numeric: tabular-nums; padding: 0 4px; }
  .count.none { color: var(--err-text); }
  .bar button { border: 0; background: none; color: inherit; display: inline-flex; padding: 4px; border-radius: 5px; cursor: pointer; }
  .bar button:hover:not(:disabled) { background: var(--panel-2); }
  .bar button:disabled { opacity: 0.4; cursor: default; }
</style>
