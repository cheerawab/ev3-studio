<script lang="ts">
  // A labelled slider with the value (used for distance, proximity, reflected/ambient light).
  interface Props {
    label: string;
    value: number;
    min: number;
    max: number;
    step?: number;
    unit?: string;
    /** Extra text after the value (e.g. inches). */
    extra?: string;
    help?: string;
    testid?: string;
    oninput: (v: number) => void;
  }
  let { label, value, min, max, step = 1, unit = '', extra = '', help, testid, oninput }: Props = $props();
</script>

<label class="slider" title={help}>
  <span class="top">
    <span class="lbl">{label}</span>
    <span class="val">{Math.round(value)}{unit}{#if extra}<small> · {extra}</small>{/if}</span>
  </span>
  <input
    type="range"
    {min}
    {max}
    {step}
    {value}
    data-testid={testid}
    oninput={(e) => oninput(Number(e.currentTarget.value))}
  />
</label>

<style>
  .slider {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    min-width: 0;
  }
  .top {
    display: flex;
    justify-content: space-between;
    gap: 6px;
    font-size: 12px;
  }
  .lbl {
    color: var(--muted, #637083);
    white-space: nowrap;
  }
  .val {
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .val small {
    font-weight: 400;
    color: var(--muted, #637083);
  }
  input {
    width: 100%;
    margin: 2px 0;
    accent-color: var(--accent-2, #2f6fde);
    touch-action: pan-y;
    height: 22px;
  }
</style>
