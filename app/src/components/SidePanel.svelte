<script lang="ts">
  // Under the simulator: the port panel; with a brick connected, tabs choose between it and the
  // brick's live values, so neither has to be scrolled to.
  import { app } from '../lib/state.svelte';
  import { t } from '../lib/i18n';
  import { brickState } from '../lib/platform/brickState.svelte';
  import PortPanel from './PortPanel.svelte';
  import BrickLive from './BrickLive.svelte';
  import Radio from '@lucide/svelte/icons/radio';
  import Cable from '@lucide/svelte/icons/cable';

  let { brick }: { brick: boolean } = $props();
  const tr = (k: string, a?: Record<string, string | number>) => t(k, a, app.lang);

  let tab = $state<'ports' | 'live'>('ports');
  // connecting shows the brick, losing it goes back to the ports
  $effect(() => {
    tab = brickState.connected ? 'live' : 'ports';
  });
  const tabs = $derived(brick && brickState.connected);
</script>

{#if tabs}
  <div class="tabs" role="tablist">
    <button role="tab" aria-selected={tab === 'ports'} class:on={tab === 'ports'} onclick={() => (tab = 'ports')} data-testid="side-ports">
      <Cable size={14} aria-hidden="true" />{tr('sim.side.ports')}
    </button>
    <button role="tab" aria-selected={tab === 'live'} class:on={tab === 'live'} onclick={() => (tab = 'live')} data-testid="side-live">
      <Radio size={14} aria-hidden="true" />{tr('sim.side.live', { name: brickState.name })}
    </button>
  </div>
{/if}
{#if tabs && tab === 'live'}
  <BrickLive />
{:else}
  <PortPanel />
{/if}

<style>
  .tabs {
    display: flex;
    gap: 4px;
    padding: 4px 8px 0;
    border-bottom: 1px solid var(--border, #d9dee8);
  }
  button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    padding: 4px 10px;
    border: 1px solid transparent;
    border-bottom: 0;
    border-radius: 7px 7px 0 0;
    background: none;
    color: var(--muted, #637083);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  button.on {
    border-color: var(--border, #d9dee8);
    background: var(--panel-2);
    color: var(--text, #1f2933);
    font-weight: 600;
    margin-bottom: -1px;
  }
</style>
