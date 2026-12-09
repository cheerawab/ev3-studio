<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import { app } from '../lib/state.svelte';
  import { t, LANGS } from '../lib/i18n';
  import { ui, changeLang, changeTheme, pickFonts, clearFonts, saveSettings } from '../lib/actions.svelte';
  import type { ThemeSetting } from '../lib/state.svelte';
  const THEMES: ThemeSetting[] = ['system', 'light', 'dark'];
  import { perf } from '../lib/doc.svelte';
  import { core } from '../lib/core';
  import { updateState, checkForUpdate } from '../lib/updater.svelte';
  import type { Lang } from '../lib/types';
  import { keys, saveKeys, resetKeys, MOTOR_SPEEDS } from '../lib/sim/keys.svelte';

  const tr = (k: string, a?: Record<string, string | number>) => (app.lang, t(k, a));
  const loaded = $derived(app.settings.fontBmps.filter(Boolean).length);
  const LANG_NAMES: Record<Lang, string> = { 'zh-Hant': '繁體中文', en: 'English' };
  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') ui.settingsOpen = false;
  }
</script>

<svelte:window onkeydown={onKey} />
<div class="overlay" role="presentation" onclick={(e) => e.target === e.currentTarget && (ui.settingsOpen = false)}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={tr('set.title')} data-testid="settings">
    <header><h2>{tr('set.title')}</h2><button class="x" onclick={() => (ui.settingsOpen = false)} aria-label={tr('set.close')} title={tr('set.close')}><X size={16} aria-hidden="true" /></button></header>

    <section>
      <h3>{tr('set.lang')}</h3>
      <div class="row">
        {#each LANGS as l (l)}
          <label class="radio"><input type="radio" name="lang" checked={app.lang === l} onchange={() => changeLang(l)} /> {LANG_NAMES[l]}</label>
        {/each}
      </div>
    </section>

    <section>
      <h3>{tr('set.theme')}</h3>
      <div class="row">
        {#each THEMES as th (th)}
          <label class="radio"><input type="radio" name="theme" checked={app.settings.theme === th} onchange={() => changeTheme(th)} /> {tr(`set.theme_${th}`)}</label>
        {/each}
      </div>
    </section>

    <section>
      <h3>{tr('set.fonts')}</h3>
      <p class="help">{tr('set.fonts_help')}</p>
      <div class="row">
        <button onclick={pickFonts}>{tr('set.fonts_pick')}</button>
        {#if loaded}<button onclick={clearFonts}>{tr('set.fonts_clear')}</button>{/if}
        <span class="muted">{loaded ? tr('set.fonts_status', { n: loaded }) : tr('set.fonts_builtin')}</span>
      </div>
    </section>

    <section>
      <h3>{tr('set.lcd_scale')}</h3>
      <div class="row">
        <select bind:value={app.settings.lcdScale} onchange={saveSettings}>
          <option value={0}>{tr('set.lcd_fit')}</option>
          <option value={1}>1×</option>
          <option value={2}>2×</option>
          <option value={3}>3×</option>
        </select>
        <label class="radio"><input type="checkbox" bind:checked={app.settings.sound} onchange={saveSettings} /> {tr('set.sound')}</label>
      </div>
    </section>

    <section>
      <h3>{tr('set.keys')}</h3>
      <p class="help">{tr('set.keys_help')}</p>
      <div class="row">
        <label class="radio"><input type="checkbox" bind:checked={keys.bind.on} onchange={saveKeys} data-testid="keys-on" /> {tr('set.keys_on')}</label>
      </div>
      <div class="row" style="margin-top: 8px">
        <label class="radio">{tr('set.keys_speed')}
          <select bind:value={keys.bind.motorSpeed} onchange={saveKeys}>
            {#each MOTOR_SPEEDS as v (v)}<option value={v}>{tr('set.keys_dps', { n: v })}</option>{/each}
          </select>
        </label>
        <button onclick={resetKeys}>{tr('set.keys_reset')}</button>
      </div>
    </section>

    <section>
      <h3>{tr('set.perf')}</h3>
      <p class="muted mono" data-testid="perf">
        {tr('st.start', { ms: perf.startMs.toFixed(0) })} · {tr('st.open', { ms: perf.openMs.toFixed(0) })} ·
        {tr('st.switch', { ms: perf.switchMs.toFixed(0) })} · {tr('st.compile', { ms: perf.compileMs.toFixed(1) })}
      </p>
    </section>

    <section>
      <h3>{tr('set.about')}</h3>
      <p class="help">{tr('set.about_text', { version: core.version() })}</p>
      <details class="help">
        <summary>{tr('set.glyph_font')}</summary>
        <pre class="license" data-testid="glyph-license">{core.glyphLicense()}</pre>
      </details>
      {#if app.desktop}
        <div class="row">
          <span class="muted">{tr('upd.version', { version: updateState.version || '?' })}</span>
          <button onclick={() => checkForUpdate(true)} disabled={updateState.checking} data-testid="check-update">{updateState.checking ? tr('upd.checking') : tr('upd.check')}</button>
        </div>
      {/if}
    </section>
  </div>
</div>

<style>
  .overlay { position: fixed; inset: 0; background: rgba(20, 28, 40, 0.45); display: grid; place-items: center; z-index: 100; }
  .dialog { background: var(--panel); color: var(--text); border-radius: 12px; padding: 16px 20px 20px; width: min(560px, 94vw); max-height: 90vh; overflow: auto; box-shadow: 0 12px 40px rgba(0,0,0,.25); }
  header { display: flex; align-items: center; }
  h2 { margin: 0; font-size: 20px; flex: 1; }
  h3 { font-size: 14px; margin: 16px 0 6px; }
  .x { border: 0; background: none; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; padding: 4px; }
  .row { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; }
  .radio { display: inline-flex; gap: 5px; align-items: center; }
  .help { font-size: 13px; color: var(--text-2); margin: 0 0 8px; line-height: 1.5; }
  .muted { color: var(--muted); font-size: 13px; }
  details summary { cursor: pointer; }
  .license { max-height: 180px; overflow: auto; white-space: pre-wrap; font-size: 11px; line-height: 1.4; margin: 6px 0 0; padding: 8px; border: 1px solid var(--border); border-radius: 6px; user-select: text; }
  .mono { font-variant-numeric: tabular-nums; }
  button, select { border: 1px solid var(--border); border-radius: 6px; padding: 5px 10px; background: var(--panel-2); color: var(--text); cursor: pointer; }
</style>
