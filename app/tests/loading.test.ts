import { describe, expect, it } from 'vitest';
import { ui, withLoading } from '../src/lib/actions.svelte';

describe('the loading card', () => {
  it('is up while the work runs, and gone after it (also when the work fails)', async () => {
    let during = '';
    const r = await withLoading('Loading… a.ev3s', () => {
      during = ui.loading;
      return 7;
    });
    expect([r, during, ui.loading]).toEqual([7, 'Loading… a.ev3s', '']);
    await expect(
      withLoading('x', () => {
        throw new Error('bad file');
      }),
    ).rejects.toThrow('bad file');
    expect(ui.loading).toBe('');
  });

  it('does not wait for a frame that never comes (hidden window)', async () => {
    const raf = globalThis.requestAnimationFrame;
    globalThis.requestAnimationFrame = () => 0; // a hidden window: the callback is never called
    try {
      const t0 = Date.now();
      await withLoading('x', () => 1);
      expect(Date.now() - t0).toBeLessThan(1000);
    } finally {
      globalThis.requestAnimationFrame = raf;
    }
  });
});
