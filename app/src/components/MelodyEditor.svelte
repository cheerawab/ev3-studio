<script lang="ts">
  // Melody editor: write notes as text or with the buttons, listen, and put them in the program as
  // a user block (def) that plays them.
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { melodyUi } from '../lib/melody.svelte';
  import { parseMelody, melodyLines, melodyNameOk, playPreview } from '../lib/melody';
  import { putPictures } from '../lib/images';
  import { ui } from '../lib/actions.svelte';
  import X from '@lucide/svelte/icons/x';
  import Play from '@lucide/svelte/icons/play';

  const tr = (k: string, a?: Record<string, string | number>) => (app.lang, t(k, a));

  let name = $state('melody');
  let text = $state('C4 C4 G4 G4 A4 A4 G4:2 F4 F4 E4 E4 D4 D4 C4:2');
  let bpm = $state(120);
  let volume = $state(100);
  let addUse = $state(true);
  let octave = $state(4);
  let len = $state('1');
  let error = $state('');
  let stop: (() => void) | null = null;

  const parsed = $derived(parseMelody(text));
  const total = $derived(parsed.notes.reduce((a, n) => a + n.beats, 0) * (60 / Math.max(20, bpm)));
  const low = $derived(parsed.notes.some((n) => n.freq > 0 && n.freq < 250));

  function add(token: string) {
    text = `${text.trim()} ${token}${len === '1' ? '' : `:${len}`}`.trim();
  }
  function back() {
    text = text.trim().split(/\s+/).slice(0, -1).join(' ');
  }
  function listen() {
    stop?.();
    stop = playPreview(parsed.notes, Math.max(20, bpm), volume);
  }
  function close() {
    stop?.();
    melodyUi.open = false;
  }
  function save() {
    const n = name.trim();
    if (!melodyNameOk(n)) {
      error = tr('pad.bad_name');
      return;
    }
    if (parsed.bad.length) {
      error = tr('mel.bad_notes', { list: parsed.bad.join(' ') });
      return;
    }
    if (!parsed.notes.length) {
      error = tr('mel.empty');
      return;
    }
    putPictures([], {
      def: { name: n, lines: melodyLines(n, parsed.notes, Math.max(20, bpm), volume) },
      use: addUse ? `${n}()` : undefined,
    });
    ui.toast = { text: tr('mel.saved', { name: n }), kind: 'ok' };
    close();
  }
  function keys(e: KeyboardEvent) {
    if (e.key === 'Escape') close();
  }

  const WHITE = ['C', 'D', 'E', 'F', 'G', 'A', 'B'];
</script>

{#if melodyUi.open}
  <div class="overlay" role="presentation" onkeydown={keys}>
    <div class="dialog" role="dialog" aria-modal="true" aria-label={tr('mel.title')} data-testid="melody" tabindex="-1">
      <header>
        <h2>{tr('mel.title')}</h2>
        <button class="x" onclick={close} aria-label={tr('pad.cancel')}><X size={16} aria-hidden="true" /></button>
      </header>

      <div class="row">
        <label>{tr('pad.name')} <input class="name" bind:value={name} spellcheck="false" data-testid="mel-name" /></label>
        <label>{tr('mel.bpm')} <input class="num" type="number" min="20" max="300" bind:value={bpm} data-testid="mel-bpm" /></label>
        <label>{tr('mel.volume')} <input class="num" type="number" min="1" max="100" bind:value={volume} /></label>
      </div>

      <div class="row keys" role="group" aria-label={tr('mel.keys')}>
        <label>{tr('mel.octave')}
          <select bind:value={octave} data-testid="mel-octave">{#each [3, 4, 5, 6] as o (o)}<option value={o}>{o}</option>{/each}</select>
        </label>
        <label>{tr('mel.length')}
          <select bind:value={len} data-testid="mel-len">
            <option value="0.25">1/4</option><option value="0.5">1/2</option><option value="1">1</option><option value="2">2</option><option value="4">4</option>
          </select>
        </label>
        {#each WHITE as k (k)}
          <button onclick={() => add(`${k}${octave}`)} data-testid={`mel-key-${k}`}>{k}</button>
        {/each}
        <button onclick={() => add(`C${octave + 1}`)}>C{octave + 1}</button>
        <button onclick={() => add('R')} data-testid="mel-rest">{tr('mel.rest')}</button>
        <button onclick={back} data-testid="mel-back">{tr('mel.back')}</button>
      </div>

      <textarea bind:value={text} rows="4" spellcheck="false" data-testid="mel-text" aria-label={tr('mel.text')}></textarea>
      <p class="muted">{tr('mel.help')}</p>
      <p class="muted" data-testid="mel-info">{tr('mel.info', { n: parsed.notes.length, s: total.toFixed(1) })}</p>
      {#if parsed.bad.length}<p class="error">{tr('mel.bad_notes', { list: parsed.bad.join(' ') })}</p>{/if}
      {#if low}<p class="muted">{tr('mel.low')}</p>{/if}
      {#if error}<p class="error" role="alert" data-testid="mel-error">{error}</p>{/if}

      <footer>
        <button onclick={listen} data-testid="mel-play"><Play size={16} aria-hidden="true" />{tr('mel.listen')}</button>
        <label class="use"><input type="checkbox" bind:checked={addUse} data-testid="mel-use" /> {tr('mel.add_use')}</label>
        <span class="gap"></span>
        <button onclick={close}>{tr('pad.cancel')}</button>
        <button class="primary" onclick={save} data-testid="mel-save">{tr('mel.save')}</button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .overlay { position: fixed; inset: 0; background: rgba(20, 28, 40, 0.45); display: grid; place-items: center; z-index: 120; }
  .dialog { background: var(--panel); color: var(--text); border-radius: 12px; padding: 14px 18px 16px; width: min(640px, 96vw); max-height: 96vh; overflow: auto; box-shadow: 0 12px 40px rgba(0,0,0,.25); outline: none; }
  header { display: flex; align-items: center; margin-bottom: 6px; }
  h2 { margin: 0; font-size: 20px; flex: 1; }
  .x { border: 0; background: none; cursor: pointer; padding: 4px; min-height: 0; display: inline-flex; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; margin: 8px 0; }
  label { display: inline-flex; align-items: center; gap: 6px; font-size: 14px; }
  button { border: 1px solid var(--border); border-radius: 8px; padding: 6px 12px; background: var(--panel-2); color: var(--text); cursor: pointer; font-size: 14px; min-height: 34px; display: inline-flex; align-items: center; gap: 6px; }
  button.primary { background: var(--accent); border-color: var(--accent); font-weight: 700; }
  input, select, textarea { border: 1px solid var(--border); border-radius: 6px; padding: 5px 8px; font-size: 14px; background: var(--panel); color: var(--text); }
  textarea { width: 100%; box-sizing: border-box; font-family: ui-monospace, Menlo, Consolas, monospace; font-size: 15px; }
  input.name { width: 120px; }
  input.num { width: 64px; }
  .keys { padding: 6px 8px; border: 1px solid var(--border); border-radius: 10px; }
  .gap { flex: 1; }
  .muted { color: var(--muted); font-size: 13px; margin: 6px 0; }
  .error { color: var(--error); font-size: 14px; margin: 6px 0; }
  footer { display: flex; align-items: center; gap: 8px; margin-top: 10px; flex-wrap: wrap; }
  .use { cursor: pointer; }
</style>
