// @vitest-environment jsdom
// Trackpad pinch zoom (lib/zoom.ts): wheel/gesture -> zoom factor, clamping, the page guard and
// the region binding; the text editor's pinch font size (lib/editor/view.ts).
import { describe, expect, it, vi } from 'vitest';
import {
  MAX_WHEEL_STEP, bindPinchZoom, clampScale, gestureStepFactor, installPageZoomGuard, isZoomWheel, quantize,
  wheelDeltaPixels, wheelZoomFactor, zoomStep,
} from '../src/lib/zoom';
import { EDITOR_FONT_DEFAULT, EDITOR_FONT_MAX, EDITOR_FONT_MIN, normalizeFontSize } from '../src/lib/editor/view';

function wheel(init: WheelEventInit): WheelEvent {
  return new WheelEvent('wheel', { bubbles: true, cancelable: true, ...init });
}

/** Safari/WKWebView GestureEvent stand-in (jsdom has no GestureEvent). */
function gesture(type: string, scale: number, clientX = 0, clientY = 0): Event {
  const e = new Event(type, { bubbles: true, cancelable: true });
  Object.assign(e, { scale, clientX, clientY });
  return e;
}

describe('wheel -> zoom factor', () => {
  it('follows the fingers of a Chromium pinch (deltaY = -100 ln scale)', () => {
    for (const s of [0.9, 0.97, 1, 1.02, 1.1, 1.2]) {
      expect(wheelZoomFactor(-100 * Math.log(s))).toBeCloseTo(s, 12);
    }
  });
  it('is proportional: many small events give the same zoom as one larger one', () => {
    let f = 1;
    for (let i = 0; i < 10; i++) f *= wheelZoomFactor(-2);
    expect(f).toBeCloseTo(wheelZoomFactor(-20), 12);
  });
  it('fingers apart (deltaY < 0) zooms in, together zooms out, no delta no zoom', () => {
    expect(wheelZoomFactor(-5)).toBeGreaterThan(1);
    expect(wheelZoomFactor(5)).toBeLessThan(1);
    expect(wheelZoomFactor(0)).toBe(1);
    expect(wheelZoomFactor(Number.NaN)).toBe(1);
  });
  it('limits one event (Ctrl + mouse-wheel notch) to MAX_WHEEL_STEP', () => {
    expect(wheelZoomFactor(100)).toBeCloseTo(1 / MAX_WHEEL_STEP, 12);
    expect(wheelZoomFactor(-120)).toBeCloseTo(MAX_WHEEL_STEP, 12);
    expect(wheelZoomFactor(-1e6)).toBeCloseTo(MAX_WHEEL_STEP, 12);
  });
  it('converts line and page delta modes to pixels like Blockly', () => {
    expect(wheelDeltaPixels(3, 0)).toBe(3);
    expect(wheelDeltaPixels(3, 1)).toBe(120);
    expect(wheelDeltaPixels(1, 2)).toBe(125);
    expect(wheelZoomFactor(0.1, 1)).toBeCloseTo(Math.exp(-0.04), 12);
    expect(wheelZoomFactor(3, 1)).toBeCloseTo(1 / MAX_WHEEL_STEP, 12);
  });
  it('treats Ctrl or Cmd + wheel as zoom', () => {
    expect(isZoomWheel({ ctrlKey: true, metaKey: false })).toBe(true);
    expect(isZoomWheel({ ctrlKey: false, metaKey: true })).toBe(true);
    expect(isZoomWheel({ ctrlKey: false, metaKey: false })).toBe(false);
  });
});

describe('gesture -> zoom factor', () => {
  it('turns the cumulative WebKit scale into per-event factors', () => {
    expect(gestureStepFactor(1, 1.1)).toBeCloseTo(1.1, 12);
    expect(gestureStepFactor(1.1, 1.21)).toBeCloseTo(1.1, 12);
    const scales = [1, 1.05, 1.2, 1.1, 0.8, 0.75];
    let f = 1;
    for (let i = 1; i < scales.length; i++) f *= gestureStepFactor(scales[i - 1], scales[i]);
    expect(f).toBeCloseTo(0.75, 12);
  });
  it('ignores broken scales', () => {
    expect(gestureStepFactor(0, 1.2)).toBe(1);
    expect(gestureStepFactor(1, 0)).toBe(1);
    expect(gestureStepFactor(1, Number.NaN)).toBe(1);
    expect(gestureStepFactor(Number.POSITIVE_INFINITY, 1)).toBe(1);
  });
});

describe('clamping and rounding', () => {
  it('clamps and quantizes', () => {
    expect(clampScale(5, 0.3, 2)).toBe(2);
    expect(clampScale(0.1, 0.3, 2)).toBe(0.3);
    expect(clampScale(1, 0.3, 2)).toBe(1);
    expect(quantize(0.72144, 1000)).toBe(0.721);
    expect(quantize(15.3, 2)).toBe(15.5);
  });
  it('zoomStep clamps to the range', () => {
    expect(zoomStep(null, 1.9, 1.25, 0.3, 2, 1000)).toEqual({ exact: 2, shown: 2 });
    expect(zoomStep(null, 0.32, 0.8, 0.3, 2, 1000)).toEqual({ exact: 0.3, shown: 0.3 });
    expect(zoomStep(null, 2, 1.1, 0.3, 2, 1000).shown).toBe(2);
  });
  it('zoomStep adds up steps too small for the rounded value', () => {
    // 0.3 * 1.001 = 0.3003 rounds back to 0.3: without the exact value a slow pinch never moves
    let exact: number | null = null;
    let shown = 0.3;
    for (let i = 0; i < 10; i++) {
      const r = zoomStep(exact, shown, 1.001, 0.3, 2, 1000);
      exact = r.exact;
      shown = r.shown;
    }
    expect(shown).toBe(quantize(0.3 * 1.001 ** 10, 1000));
    expect(shown).toBeGreaterThan(0.3);
  });
  it('zoomStep restarts from the shown value after a change elsewhere (zoom buttons)', () => {
    const r = zoomStep(0.7004, 1.5, 1.1, 0.3, 2, 1000);
    expect(r.exact).toBeCloseTo(1.65, 12);
    expect(r.shown).toBe(1.65);
  });
  it('zoomStep ignores invalid factors', () => {
    expect(zoomStep(null, 1, Number.NaN, 0.3, 2, 1000)).toEqual({ exact: 1, shown: 1 });
    expect(zoomStep(null, 1, -2, 0.3, 2, 1000)).toEqual({ exact: 1, shown: 1 });
  });
  it('editor font sizes stay in range in half pixels', () => {
    expect(normalizeFontSize(16.2)).toBe(16);
    expect(normalizeFontSize(16.3)).toBe(16.5);
    expect(normalizeFontSize(1)).toBe(EDITOR_FONT_MIN);
    expect(normalizeFontSize(99)).toBe(EDITOR_FONT_MAX);
    expect(normalizeFontSize('x')).toBe(EDITOR_FONT_DEFAULT);
    expect(normalizeFontSize(Number.NaN)).toBe(EDITOR_FONT_DEFAULT);
  });
});

describe('page zoom guard', () => {
  it('cancels pinch (Ctrl + wheel) and WebKit gestures, but not scrolling', () => {
    const remove = installPageZoomGuard(window);
    const el = document.createElement('div');
    document.body.append(el);
    try {
      const pinch = wheel({ ctrlKey: true, deltaY: -3 });
      el.dispatchEvent(pinch);
      expect(pinch.defaultPrevented).toBe(true);
      const scroll = wheel({ deltaY: 30, deltaX: 10 });
      el.dispatchEvent(scroll);
      expect(scroll.defaultPrevented).toBe(false);
      for (const t of ['gesturestart', 'gesturechange', 'gestureend']) {
        const g = gesture(t, 1.2);
        el.dispatchEvent(g);
        expect(g.defaultPrevented).toBe(true);
      }
      // a region that stops propagation cannot bring page zoom back (capture phase at the window)
      el.addEventListener('wheel', (e) => e.stopPropagation(), { capture: true });
      const stopped = wheel({ ctrlKey: true, deltaY: 2 });
      el.dispatchEvent(stopped);
      expect(stopped.defaultPrevented).toBe(true);
    } finally {
      remove();
      el.remove();
    }
    const after = wheel({ ctrlKey: true, deltaY: -3 });
    document.body.dispatchEvent(after);
    expect(after.defaultPrevented).toBe(false);
  });
});

describe('bindPinchZoom', () => {
  function setup(accept?: (t: EventTarget | null) => boolean) {
    const host = document.createElement('div');
    const inner = document.createElement('div');
    host.append(inner);
    document.body.append(host);
    const zoom = vi.fn();
    const innerWheel = vi.fn();
    inner.addEventListener('wheel', innerWheel);
    const unbind = bindPinchZoom(host, { zoom, accept });
    return { host, inner, zoom, innerWheel, done: () => (unbind(), host.remove()) };
  }

  it('zooms on Ctrl/Cmd + wheel at the pointer and hides the event from the region', () => {
    const s = setup();
    const e = wheel({ ctrlKey: true, deltaY: -10, clientX: 120, clientY: 80 });
    s.inner.dispatchEvent(e);
    expect(e.defaultPrevented).toBe(true);
    expect(s.innerWheel).not.toHaveBeenCalled();
    expect(s.zoom).toHaveBeenCalledTimes(1);
    expect(s.zoom.mock.calls[0][0]).toBeCloseTo(Math.exp(0.1), 12);
    expect(s.zoom.mock.calls[0].slice(1)).toEqual([120, 80]);
    s.inner.dispatchEvent(wheel({ metaKey: true, deltaY: 4, clientX: 5, clientY: 6 }));
    expect(s.zoom).toHaveBeenCalledTimes(2);
    expect(s.zoom.mock.calls[1][0]).toBeLessThan(1);
    s.done();
  });

  it('leaves two-finger slides and the mouse wheel to the region (scrolling)', () => {
    const s = setup();
    const e = wheel({ deltaY: 40, deltaX: -15 });
    s.inner.dispatchEvent(e);
    expect(e.defaultPrevented).toBe(false);
    expect(s.innerWheel).toHaveBeenCalledTimes(1);
    expect(s.zoom).not.toHaveBeenCalled();
    s.done();
  });

  it('zooms on WebKit gesture events by the change of scale, around the gesture point', () => {
    const s = setup();
    const start = gesture('gesturestart', 1, 200, 150);
    s.inner.dispatchEvent(start);
    expect(start.defaultPrevented).toBe(true);
    s.inner.dispatchEvent(gesture('gesturechange', 1.2, 200, 150));
    s.inner.dispatchEvent(gesture('gesturechange', 1.44, 200, 150));
    s.inner.dispatchEvent(gesture('gesturechange', 1.44, 200, 150)); // no change: no call
    // a Ctrl + wheel that WebKit might send for the same pinch must not zoom a second time
    s.inner.dispatchEvent(wheel({ ctrlKey: true, deltaY: -10 }));
    s.inner.dispatchEvent(gesture('gesturechange', 0.72, 200, 150));
    const end = gesture('gestureend', 0.72, 200, 150);
    s.inner.dispatchEvent(end);
    expect(end.defaultPrevented).toBe(true);
    const factors = s.zoom.mock.calls.map((c) => c[0] as number);
    expect(factors).toHaveLength(3);
    expect(factors[0]).toBeCloseTo(1.2, 12);
    expect(factors[1]).toBeCloseTo(1.2, 12);
    expect(factors[2]).toBeCloseTo(0.5, 12);
    expect(factors.reduce((a, b) => a * b, 1)).toBeCloseTo(0.72, 12);
    for (const c of s.zoom.mock.calls) expect(c.slice(1)).toEqual([200, 150]);
    s.done();
  });

  it('uses the last pointer position when a gesture has no coordinates', () => {
    const s = setup();
    const move = new Event('pointermove', { bubbles: true });
    Object.assign(move, { clientX: 33, clientY: 44 });
    s.inner.dispatchEvent(move);
    s.inner.dispatchEvent(gesture('gesturestart', 1));
    s.inner.dispatchEvent(gesture('gesturechange', 1.1));
    expect(s.zoom.mock.calls[0].slice(1)).toEqual([33, 44]);
    s.done();
  });

  it('ignores pinches the region does not accept, but still keeps the page from zooming', () => {
    const s = setup(() => false);
    const e = wheel({ ctrlKey: true, deltaY: -10 });
    s.inner.dispatchEvent(e);
    s.inner.dispatchEvent(gesture('gesturestart', 1));
    const g = gesture('gesturechange', 1.3);
    s.inner.dispatchEvent(g);
    expect(e.defaultPrevented).toBe(true);
    expect(g.defaultPrevented).toBe(true);
    expect(s.innerWheel).not.toHaveBeenCalled();
    expect(s.zoom).not.toHaveBeenCalled();
    s.done();
  });

  it('stops listening after unbind', () => {
    const s = setup();
    s.done();
    const e = wheel({ ctrlKey: true, deltaY: -10 });
    s.inner.dispatchEvent(e);
    expect(s.zoom).not.toHaveBeenCalled();
    expect(e.defaultPrevented).toBe(false);
  });
});

describe('text editor pinch', () => {
  it('changes the font size (not the page) and reports it', async () => {
    const { TextEditor } = await import('../src/lib/editor/view');
    const host = document.createElement('div');
    document.body.append(host);
    const sizes: number[] = [];
    const ed = new TextEditor(host, 'wait 1\n', { onChange() {}, onUndo() {}, onRedo() {}, fontSize: 15, onFontSize: (px) => sizes.push(px) });
    try {
      expect(ed.view.dom.style.fontSize).toBe('15px');
      // a slow pinch: each event alone is less than half a pixel, together they add up
      for (let i = 0; i < 20; i++) {
        const e = wheel({ ctrlKey: true, deltaY: -1 });
        ed.view.contentDOM.dispatchEvent(e);
        expect(e.defaultPrevented).toBe(true);
      }
      const expected = normalizeFontSize(15 * Math.exp(0.2));
      expect(ed.getFontSize()).toBe(expected);
      expect(ed.view.dom.style.fontSize).toBe(`${expected}px`);
      expect(sizes.at(-1)).toBe(expected);
      // pinch together a lot: stops at the minimum
      for (let i = 0; i < 40; i++) ed.view.contentDOM.dispatchEvent(wheel({ ctrlKey: true, deltaY: 30 }));
      expect(ed.getFontSize()).toBe(EDITOR_FONT_MIN);
      // the setting applied from outside
      expect(ed.setFontSize(18)).toBe(true);
      expect(ed.setFontSize(18)).toBe(false);
      expect(ed.view.dom.style.fontSize).toBe('18px');
      // plain wheel: scrolling, font unchanged
      const scroll = wheel({ deltaY: 50 });
      ed.view.contentDOM.dispatchEvent(scroll);
      expect(scroll.defaultPrevented).toBe(false);
      expect(ed.getFontSize()).toBe(18);
    } finally {
      ed.destroy();
      host.remove();
    }
  });
});
