// Values of the port panel controls and how they map to VM sensor modes (ev3-vm README):
// touch 0 = pressed; colour 0 reflected %, 1 ambient %, 2 colour 0..7; ultrasonic 0 cm, 1 inch;
// gyro 0 angle (physical), 1 rate °/s; infrared 0 proximity 0..100.
import type { SensorDevice } from '../types';

export interface SensorInputs {
  /** Touch button held with the pointer / keyboard. */
  touchHeld: boolean;
  /** Touch "keep pressed" toggle. */
  touchLatched: boolean;
  reflected: number;
  ambient: number;
  /** 0 none 1 black 2 blue 3 green 4 yellow 5 red 6 white 7 brown */
  color: number;
  distanceCm: number;
  proximity: number;
  /** Physical gyro angle (unwrapped degrees). */
  gyroAngle: number;
  /** Gyro rate °/s (computed from the drag speed). */
  gyroRate: number;
}

export function defaultInputs(): SensorInputs {
  return {
    touchHeld: false,
    touchLatched: false,
    reflected: 50,
    ambient: 20,
    color: 0,
    distanceCm: 50,
    proximity: 50,
    gyroAngle: 0,
    gyroRate: 0,
  };
}

export const US_MAX_CM = 255;

export function touchPressed(s: SensorInputs): boolean {
  return s.touchHeld || s.touchLatched;
}

function clamp(v: number, lo: number, hi: number): number {
  return Number.isFinite(v) ? Math.max(lo, Math.min(hi, v)) : lo;
}

/** (mode, value) pairs the VM needs for a device of `kind` with these control values. */
export function sensorValues(kind: SensorDevice, s: SensorInputs): [number, number][] {
  switch (kind) {
    case 'touch':
      return [[0, touchPressed(s) ? 1 : 0]];
    case 'color':
      return [
        [0, clamp(s.reflected, 0, 100)],
        [1, clamp(s.ambient, 0, 100)],
        [2, Math.round(clamp(s.color, 0, 7))],
      ];
    case 'ultrasonic': {
      const cm = clamp(s.distanceCm, 0, US_MAX_CM);
      return [
        [0, cm],
        [1, cm / 2.54],
      ];
    }
    case 'infrared':
      return [[0, clamp(s.proximity, 0, 100)]];
    case 'gyro':
      return [
        [0, Number.isFinite(s.gyroAngle) ? s.gyroAngle : 0],
        [1, Number.isFinite(s.gyroRate) ? s.gyroRate : 0],
      ];
    default:
      return [];
  }
}

/** The 8 EV3 colour sensor colours (id = mode-2 value) with original swatch colours. */
export const EV3_COLORS: { id: number; css: string }[] = [
  { id: 0, css: 'transparent' },
  { id: 1, css: '#1d1d1f' },
  { id: 2, css: '#2463d8' },
  { id: 3, css: '#2f9e4a' },
  { id: 4, css: '#f4c81b' },
  { id: 5, css: '#d8342a' },
  { id: 6, css: '#ffffff' },
  { id: 7, css: '#8b5a2b' },
];

/**
 * Typical reflected-light % for each colour (a convenience: picking a colour also moves the
 * reflected slider). Rough values, not measured on a real sensor.
 */
export const TYPICAL_REFLECTED = [1, 5, 12, 14, 62, 55, 88, 15];
