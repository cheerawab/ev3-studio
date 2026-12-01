<script lang="ts">
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { perf } from '../lib/doc.svelte';
  import { ui } from '../lib/actions.svelte';

  const tr = (k: string, a?: Record<string, string | number>) => (app.lang, t(k, a));
</script>

<footer class="status" data-testid="statusbar">
  <span class="file">{app.fileName}{app.dirty ? ' •' : ''}</span>
  {#if app.dirty}<span class="muted">{tr('st.unsaved')}</span>{/if}
  <span class="msg" class:err={ui.toast?.kind === 'error'} data-testid="status-msg">{ui.busy || app.status || tr('st.ready')}</span>
  <span class="perf">
    {#if perf.compileMs}{tr('st.compile', { ms: perf.compileMs.toFixed(1) })}{/if}
    {#if perf.switchMs} · {tr('st.switch', { ms: perf.switchMs.toFixed(0) })}{/if}
  </span>
</footer>

<style>
  .status { display: flex; gap: 12px; align-items: center; padding: 3px 10px; font-size: 12px; background: var(--status-bg); color: var(--text-2); border-top: 1px solid var(--border); white-space: nowrap; overflow: hidden; }
  .file { font-weight: 600; }
  .muted { color: var(--muted); }
  .msg { flex: 1; overflow: hidden; text-overflow: ellipsis; }
  .msg.err { color: var(--error); font-weight: 600; }
  .perf { color: var(--muted); font-variant-numeric: tabular-nums; }
</style>
