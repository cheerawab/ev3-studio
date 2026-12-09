<script lang="ts">
  // A key cap in the port panel: shows the key bound to one action of a port. Click it, then
  // press the key to use (Esc leaves it, Backspace clears it).
  import { app } from '../../lib/state.svelte';
  import { t } from '../../lib/i18n';
  import { keys, keyLabel } from '../../lib/sim/keys.svelte';

  interface Props {
    kind: 'motor' | 'sensor';
    /** 0..3 */
    index: number;
    slot: 0 | 1;
    /** what the key does (for screen readers and the tooltip) */
    label: string;
  }
  let { kind, index, slot, label }: Props = $props();

  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);
  const code = $derived((kind === 'motor' ? keys.bind.motors : keys.bind.sensors)[index][slot]);
  const waiting = $derived(keys.capture?.kind === kind && keys.capture.index === index && keys.capture.slot === slot);

  function click(e: MouseEvent) {
    keys.capture = waiting ? null : { kind, index, slot };
    (e.currentTarget as HTMLElement).blur();
  }
</script>

<button
  class="chip"
  class:waiting
  class:none={!code}
  title="{label}. {tr('sim.keys.bind_help')}"
  aria-label={label}
  data-testid="key-{kind}-{index}-{slot}"
  onclick={click}
>{waiting ? tr('sim.keys.press') : code ? keyLabel(code) : '-'}</button>

<style>
  .chip {
    min-width: 24px;
    height: 20px;
    padding: 0 5px;
    border: 1px solid var(--border, #d9dee8);
    border-bottom-width: 2px;
    border-radius: 5px;
    background: var(--panel-2);
    color: var(--text, #1f2933);
    font: inherit;
    font-size: 11px;
    font-weight: 700;
    line-height: 1;
    cursor: pointer;
    white-space: nowrap;
  }
  .chip.none {
    color: var(--muted, #637083);
    font-weight: 400;
  }
  .chip:hover {
    border-color: var(--accent-2, #2f6fde);
  }
  .chip.waiting {
    border-color: var(--accent, #ff9f1a);
    background: var(--warn-bg);
    color: var(--warn-text);
    font-weight: 600;
  }
</style>
