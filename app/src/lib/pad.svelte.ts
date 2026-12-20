// State of the drawing pad dialog (DrawPad.svelte).
export const pad = $state({ open: false, name: '' });

/** Opens the pad on the picture `name`, or on a new picture. */
export function openPad(name = ''): void {
  pad.name = name;
  pad.open = true;
}
