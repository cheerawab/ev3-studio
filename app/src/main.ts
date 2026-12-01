import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import { initCore } from './lib/core';
import { installPageZoomGuard } from './lib/zoom';

// The page itself never zooms by pinch; the block workspace and the text editor zoom themselves.
installPageZoomGuard(window);

// Unexpected script errors: keep them in a list (window.__ev3errors) and show the last one in the
// status bar, so a broken editor is never silent (the desktop WebView has no visible console).
const errors: string[] = [];
(window as unknown as { __ev3errors: string[] }).__ev3errors = errors;
function report(msg: string): void {
  errors.push(msg);
  void import('./lib/state.svelte').then(({ app }) => (app.status = `錯誤 / Error: ${msg}`));
}
window.addEventListener('error', (e) => report(`${e.message} @ ${e.filename?.split('/').pop()}:${e.lineno}`));
window.addEventListener('unhandledrejection', (e) => report(String((e.reason as Error)?.stack ?? e.reason)));

const t0 = performance.now();
(window as unknown as { __ev3StartT0: number }).__ev3StartT0 = t0;

initCore().then(() => {
  mount(App, { target: document.getElementById('app')! });
});
