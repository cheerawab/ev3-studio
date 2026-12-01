<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { EXAMPLES } from '../lib/examples';
  import { ui, openExample } from '../lib/actions.svelte';
  import { core } from '../lib/core';
  import type { Example } from '../lib/examples';
  import Hand from '@lucide/svelte/icons/hand';
  import Cog from '@lucide/svelte/icons/cog';
  import Gamepad2 from '@lucide/svelte/icons/gamepad-2';
  import Fish from '@lucide/svelte/icons/fish';

  const CARD_ICON: Record<Example['icon'], typeof Fish> = { hello: Hand, motor: Cog, game: Gamepad2, fish: Fish };

  const tr = (k: string, a?: Record<string, string | number>) => (app.lang, t(k, a));
  const NAMES: Record<string, [string, string]> = {
    large: ['大型馬達', 'large motor'], medium: ['中型馬達', 'medium motor'], touch: ['觸碰', 'touch'],
    color: ['顏色', 'colour'], ultrasonic: ['超音波', 'ultrasonic'], gyro: ['陀螺儀', 'gyro'], infrared: ['紅外線', 'infrared'],
  };
  function needs(src: string): string {
    const p = core.inferPorts(src);
    if (!p) return '';
    const zh = app.lang === 'zh-Hant' ? 0 : 1;
    const parts: string[] = [];
    p.motors.forEach((m, i) => m !== 'none' && parts.push(`${'ABCD'[i]} ${NAMES[m][zh]}`));
    p.sensors.forEach((s, i) => s !== 'none' && parts.push(`${i + 1} ${NAMES[s][zh]}`));
    return parts.length ? tr('ex.ports', { ports: parts.join('、') }) : tr('ex.buttons_only');
  }
  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') ui.examplesOpen = false;
  }
</script>

<svelte:window onkeydown={onKey} />
<div class="overlay" role="presentation" onclick={(e) => e.target === e.currentTarget && (ui.examplesOpen = false)}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={tr('ex.title')} data-testid="examples">
    <header><h2>{tr('ex.title')}</h2><button class="x" onclick={() => (ui.examplesOpen = false)} aria-label={tr('set.close')} title={tr('set.close')}><X size={16} aria-hidden="true" /></button></header>
    <div class="grid">
      {#each EXAMPLES as ex (ex.id)}
        {@const CardIcon = CARD_ICON[ex.icon]}
        <button class="card" onclick={() => openExample(ex.id)} data-testid={`example-${ex.id}`}>
          <span class="icon"><CardIcon size={34} strokeWidth={1.75} aria-hidden="true" /></span>
          <span class="title">{tr(ex.title)}</span>
          <span class="desc">{tr(ex.desc)}</span>
          <span class="needs">{needs(ex.source)}</span>
        </button>
      {/each}
    </div>
  </div>
</div>

<style>
  .overlay { position: fixed; inset: 0; background: rgba(20, 28, 40, 0.45); display: grid; place-items: center; z-index: 100; }
  .dialog { background: var(--panel); color: var(--text); border-radius: 12px; padding: 16px 20px 20px; width: min(760px, 94vw); box-shadow: 0 12px 40px rgba(0,0,0,.25); }
  header { display: flex; align-items: center; }
  h2 { margin: 0 0 12px; font-size: 20px; flex: 1; }
  .x { border: 0; background: none; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; padding: 4px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: 12px; }
  .card { display: flex; flex-direction: column; gap: 6px; align-items: flex-start; text-align: left; padding: 14px; border-radius: 10px;
    border: 2px solid var(--border); background: var(--panel-2); cursor: pointer; min-height: 170px; }
  .card:hover { border-color: var(--accent); background: var(--hover); }
  .icon { display: inline-flex; color: var(--accent-2, #2f6fde); }
  .title { font-weight: 700; font-size: 15px; }
  .desc { font-size: 13px; color: var(--text-2); }
  .needs { font-size: 12px; color: var(--muted); margin-top: auto; }
</style>
