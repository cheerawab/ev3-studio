// Brick connection state (desktop only), read by the toolbar and the connect dialog.
export const brickState = $state({
  connected: false,
  name: '',
  firmware: '',
  battery: 0,
  /** Non-fatal problems of the last scan (translated). */
  warnings: [] as string[],
});
