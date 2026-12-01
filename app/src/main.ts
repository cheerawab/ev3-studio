import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import { initCore } from './lib/core';
import { installPageZoomGuard } from './lib/zoom';

// The page itself never zooms by pinch; the block workspace and the text editor zoom themselves.
installPageZoomGuard(window);

const t0 = performance.now();
(window as unknown as { __ev3StartT0: number }).__ev3StartT0 = t0;

initCore().then(() => {
  mount(App, { target: document.getElementById('app')! });
});
