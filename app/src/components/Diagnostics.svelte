<script lang="ts">
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { reveal } from '../lib/doc.svelte';
  import { ui } from '../lib/actions.svelte';

  const tr = (k: string, a?: Record<string, string | number>) => (app.lang, t(k, a));
  const errors = $derived(app.diagnostics.filter((d) => d.severity === 'error').length);
  const warnings = $derived(app.diagnostics.length - errors);
</script>

<section class="diag" class:open={ui.diagnosticsOpen} data-testid="diagnostics">
  <button class="head" onclick={() => (ui.diagnosticsOpen = !ui.diagnosticsOpen)}>
    <span class="title">{tr('diag.title')}</span>
    {#if errors}<span class="badge err">{tr('diag.errors', { n: errors })}</span>{/if}
    {#if warnings}<span class="badge warn">{tr('diag.warnings', { n: warnings })}</span>{/if}
    {#if !errors && !warnings}<span class="ok">{tr('diag.none')}</span>{/if}
    <span class="spacer"></span>
    <span class="toggle">{ui.diagnosticsOpen ? '▾' : '▴'}</span>
  </button>
  {#if ui.diagnosticsOpen && app.diagnostics.length}
    <ul>
      {#each app.diagnostics as d, i (i)}
        <li>
          <button class="item" onclick={() => reveal(d)}>
            <span class="sev" class:err={d.severity === 'error'}>{d.severity === 'error' ? '⛔' : '⚠️'}</span>
            {#if d.line > 0}<span class="loc">{tr('diag.line', { line: d.line })}</span>{:else if d.blockId}<span class="loc">{tr('diag.block')}</span>{/if}
            <span class="msg">{d.message}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .diag { border-top: 1px solid var(--border); background: #fff; font-size: 13px; max-height: 30%; display: flex; flex-direction: column; }
  .head { display: flex; align-items: center; gap: 8px; padding: 4px 10px; border: 0; background: #f6f8fb; cursor: pointer; text-align: left; }
  .title { font-weight: 700; }
  .badge { border-radius: 10px; padding: 1px 8px; font-size: 12px; color: #fff; }
  .badge.err { background: var(--error); }
  .badge.warn { background: var(--warning); }
  .ok { color: var(--ok); }
  .spacer { flex: 1; }
  ul { list-style: none; margin: 0; padding: 0; overflow: auto; }
  .item { display: flex; gap: 8px; width: 100%; border: 0; background: none; padding: 4px 10px; text-align: left; cursor: pointer; font-size: 13px; }
  .item:hover { background: #fff3d6; }
  .loc { color: var(--muted); white-space: nowrap; min-width: 4.5em; }
  .msg { flex: 1; }
</style>
