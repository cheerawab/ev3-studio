// Trackpad pinch / Ctrl(Cmd)+wheel zoom for the editor regions, and the guard that keeps the page
// itself from zooming.
//
// How a pinch reaches the page:
// - Chromium, Firefox, WebView2 (Windows): `wheel` events with `ctrlKey = true` (Chromium sends
//   deltaY = -100·ln(scale), so exp(-deltaY / 100) gives back the finger's scale).
// - Safari / WKWebView (the Tauri window on macOS): `gesturestart` / `gesturechange` /
//   `gestureend` with a cumulative `scale` (1 at the start of the gesture).
// A two-finger slide is a plain `wheel` (deltaX/deltaY) and is left to the region (scrolling).

/** Same multipliers as Blockly's `getScrollDeltaPixels` (line / page delta modes). */
const LINE_PX = 40;
const PAGE_PX = 125;
/** ln(zoom factor) per pixel of wheel deltaY: the inverse of Chromium's pinch -> wheel mapping. */
export const WHEEL_ZOOM_RATE = 0.01;
/** Largest zoom change of one wheel event (a mouse-wheel notch with Ctrl is 100–120 px). */
export const MAX_WHEEL_STEP = 1.25;

export const GESTURE_EVENTS = ['gesturestart', 'gesturechange', 'gestureend'] as const;

/** True for a wheel event that means "zoom" inside an editor region: a pinch or Ctrl/Cmd + wheel. */
export function isZoomWheel(e: { ctrlKey: boolean; metaKey: boolean }): boolean {
  return e.ctrlKey || e.metaKey;
}

/** Wheel delta in pixels (deltaMode 0 pixels, 1 lines, 2 pages). */
export function wheelDeltaPixels(delta: number, deltaMode: number): number {
  if (!Number.isFinite(delta)) return 0;
  if (deltaMode === 1) return delta * LINE_PX;
  if (deltaMode === 2) return delta * PAGE_PX;
  return delta;
}

/**
 * Zoom factor of one zoom wheel event: proportional to the gesture (fingers apart = deltaY < 0 =
 * factor > 1), limited to [1 / MAX_WHEEL_STEP, MAX_WHEEL_STEP] per event.
 */
export function wheelZoomFactor(deltaY: number, deltaMode = 0): number {
  const limit = Math.log(MAX_WHEEL_STEP);
  const step = -wheelDeltaPixels(deltaY, deltaMode) * WHEEL_ZOOM_RATE;
  return Math.exp(Math.max(-limit, Math.min(limit, step)));
}

/** Zoom factor between two `gesturechange` events (`scale` is cumulative since `gesturestart`). */
export function gestureStepFactor(prevScale: number, scale: number): number {
  if (!(prevScale > 0) || !(scale > 0) || !Number.isFinite(prevScale) || !Number.isFinite(scale)) return 1;
  return scale / prevScale;
}

export function clampScale(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

/** Rounds to `1 / perUnit` steps (Blockly keeps the scale at 3 decimals: perUnit = 1000). */
export function quantize(value: number, perUnit: number): number {
  return Math.round(value * perUnit) / perUnit;
}

/**
 * One step of a continuous zoom whose shown value is rounded (`perUnit`). `exact` is the unrounded
 * value carried between events, so many small pinch events still add up; it is dropped when the
 * shown value was changed elsewhere (zoom buttons, settings). Returns the new exact and shown values.
 */
export function zoomStep(
  exact: number | null,
  shown: number,
  factor: number,
  min: number,
  max: number,
  perUnit: number,
): { exact: number; shown: number } {
  const base = exact !== null && Math.abs(quantize(exact, perUnit) - shown) < 1e-9 ? exact : shown;
  const f = Number.isFinite(factor) && factor > 0 ? factor : 1;
  const next = clampScale(base * f, min, max);
  return { exact: next, shown: quantize(next, perUnit) };
}

/**
 * Keeps the browser / webview from zooming the whole page by pinch: Ctrl+wheel and Safari gesture
 * events are cancelled at the window (capture phase, so it runs before any region handler).
 * Regions that want to zoom themselves use `bindPinchZoom`. Returns a function that removes the guard.
 */
export function installPageZoomGuard(win: Window): () => void {
  const onWheel = (e: WheelEvent) => {
    if (e.ctrlKey) e.preventDefault();
  };
  const onGesture = (e: Event) => e.preventDefault();
  const opts: AddEventListenerOptions = { passive: false, capture: true };
  win.addEventListener('wheel', onWheel, opts);
  for (const t of GESTURE_EVENTS) win.addEventListener(t, onGesture, opts);
  return () => {
    win.removeEventListener('wheel', onWheel, opts);
    for (const t of GESTURE_EVENTS) win.removeEventListener(t, onGesture, opts);
  };
}

export interface PinchZoomOptions {
  /** Zoom by `factor` (> 1 = larger) around the client point. */
  zoom(factor: number, clientX: number, clientY: number): void;
  /** Return false to ignore a pinch that starts on `target` (the page still does not zoom). */
  accept?(target: EventTarget | null): boolean;
}

/** After a WebKit gesture event, zoom wheel events are ignored this long (no double zoom). */
const GESTURE_QUIET_MS = 250;

type GestureLike = Event & { scale?: number; clientX?: number; clientY?: number };

/**
 * Makes `el` zoom on a trackpad pinch (wheel with Ctrl, or WebKit gesture events) and on Ctrl/Cmd +
 * mouse wheel. Plain wheel events (two-finger slide, mouse wheel) are not touched. Zoom wheel
 * events are stopped in the capture phase, so the region's own wheel handlers (Blockly scrolling,
 * flyout scrolling) never see them. Returns a function that removes the listeners.
 */
export function bindPinchZoom(el: HTMLElement, opts: PinchZoomOptions): () => void {
  const accept = opts.accept ?? (() => true);
  let pointer: { x: number; y: number } | null = null;
  let lastGesture = -Infinity;
  let prevScale = 1;
  let accepted = false;
  let at = { x: 0, y: 0 };

  const center = () => {
    const r = el.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  };
  const where = (e: GestureLike) =>
    typeof e.clientX === 'number' && typeof e.clientY === 'number' && Number.isFinite(e.clientX) && Number.isFinite(e.clientY) && (e.clientX !== 0 || e.clientY !== 0)
      ? { x: e.clientX, y: e.clientY }
      : (pointer ?? center());

  const onWheel = (e: WheelEvent) => {
    if (!isZoomWheel(e)) return;
    e.preventDefault();
    e.stopPropagation();
    pointer = { x: e.clientX, y: e.clientY };
    if (performance.now() - lastGesture < GESTURE_QUIET_MS) return;
    if (!accept(e.target)) return;
    opts.zoom(wheelZoomFactor(e.deltaY, e.deltaMode), e.clientX, e.clientY);
  };
  const onPointerMove = (e: PointerEvent) => {
    pointer = { x: e.clientX, y: e.clientY };
  };
  const onGestureStart = (ev: Event) => {
    const e = ev as GestureLike;
    e.preventDefault();
    lastGesture = performance.now();
    prevScale = e.scale && e.scale > 0 ? e.scale : 1;
    accepted = accept(e.target);
    at = where(e);
  };
  const onGestureChange = (ev: Event) => {
    const e = ev as GestureLike;
    e.preventDefault();
    lastGesture = performance.now();
    const scale = e.scale ?? 1;
    const f = gestureStepFactor(prevScale, scale);
    if (scale > 0 && Number.isFinite(scale)) prevScale = scale;
    if (accepted && f !== 1) opts.zoom(f, at.x, at.y);
  };
  const onGestureEnd = (ev: Event) => {
    ev.preventDefault();
    lastGesture = performance.now();
    prevScale = 1;
    accepted = false;
  };

  const active: AddEventListenerOptions = { passive: false, capture: true };
  el.addEventListener('wheel', onWheel, active);
  el.addEventListener('pointermove', onPointerMove, { passive: true });
  el.addEventListener('gesturestart', onGestureStart, active);
  el.addEventListener('gesturechange', onGestureChange, active);
  el.addEventListener('gestureend', onGestureEnd, active);
  return () => {
    el.removeEventListener('wheel', onWheel, active);
    el.removeEventListener('pointermove', onPointerMove);
    el.removeEventListener('gesturestart', onGestureStart, active);
    el.removeEventListener('gesturechange', onGestureChange, active);
    el.removeEventListener('gestureend', onGestureEnd, active);
  };
}
