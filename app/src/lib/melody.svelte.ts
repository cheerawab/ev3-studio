// State of the melody editor dialog (MelodyEditor.svelte).
export const melodyUi = $state({ open: false });
export const openMelody = () => (melodyUi.open = true);
