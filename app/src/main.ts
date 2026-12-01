import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import { initCore } from './lib/core';

const t0 = performance.now();
(window as unknown as { __ev3StartT0: number }).__ev3StartT0 = t0;

initCore().then(() => {
  mount(App, { target: document.getElementById('app')! });
});
