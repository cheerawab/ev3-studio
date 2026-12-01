// Brick status light: firmware LED pattern (bytecodes.h LED_BLACK = 0 .. LED_ORANGE_PULSE = 9)
// -> colour + animation. The flash/pulse timing lives in the kernel driver (not in the reference
// sources); the CSS animations in Simulator.svelte are an approximation (flash = 2 blinks/s,
// pulse = soft breathing once per second).

export type LedColor = 'green' | 'red' | 'orange';
export type LedMode = 'off' | 'steady' | 'flash' | 'pulse';

export interface LedInfo {
  color: LedColor | null;
  mode: LedMode;
}

const COLORS: LedColor[] = ['green', 'red', 'orange'];

export function ledInfo(pattern: number): LedInfo {
  if (!Number.isInteger(pattern) || pattern <= 0 || pattern > 9) return { color: null, mode: 'off' };
  const color = COLORS[(pattern - 1) % 3];
  const mode: LedMode = pattern <= 3 ? 'steady' : pattern <= 6 ? 'flash' : 'pulse';
  return { color, mode };
}

/** CSS colours of the light (original palette). */
export const LED_CSS: Record<LedColor, string> = {
  green: '#36d46a',
  red: '#ff3b30',
  orange: '#ff9500',
};
