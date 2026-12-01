// Dial geometry: pointer angle around a centre, unwrapping into multi-turn angles, gyro rate from
// drag speed. Convention: 0° = 12 o'clock, clockwise positive (a motor turned clockwise counts up).

/** Angle of (x, y) around (cx, cy) in degrees, range (-180, 180]. */
export function pointerAngle(cx: number, cy: number, x: number, y: number): number {
  return (Math.atan2(x - cx, cy - y) * 180) / Math.PI;
}

/** Shortest signed difference `a - b` in (-180, 180]. */
export function angleDelta(a: number, b: number): number {
  let d = (a - b) % 360;
  if (d > 180) d -= 360;
  else if (d <= -180) d += 360;
  return d;
}

/** 0 <= result < 360. */
export function mod360(a: number): number {
  const r = a % 360;
  return r < 0 ? r + 360 : r;
}

/**
 * Accumulates successive pointer angles (each in (-180, 180]) into an unwrapped angle that keeps
 * counting past ±180/±360, starting from `start` (the dial's angle when the drag began). The dial
 * turns by the pointer's angular movement, so grabbing it does not make it jump.
 */
export class AngleUnwrapper {
  value: number;
  private last: number;
  constructor(start: number, pointerDeg: number) {
    this.value = start;
    this.last = pointerDeg;
  }
  update(pointerDeg: number): number {
    this.value += angleDelta(pointerDeg, this.last);
    this.last = pointerDeg;
    return this.value;
  }
}

/** Maximum rate of the EV3 gyro sensor (°/s). */
export const GYRO_MAX_RATE = 440;

/**
 * One step of the gyro rate model: a first-order follower (time constant `tau` s) of the measured
 * drag speed `deltaDeg / dt`, so the rate decays to 0 when the dial stops; clamped to ±440 °/s.
 */
export function gyroRateStep(rate: number, deltaDeg: number, dt: number, tau = 0.12): number {
  if (!(dt > 0)) return rate;
  const measured = deltaDeg / dt;
  const a = 1 - Math.exp(-dt / tau);
  let r = rate + (measured - rate) * a;
  if (deltaDeg === 0 && Math.abs(r) < 0.5) r = 0;
  return Math.max(-GYRO_MAX_RATE, Math.min(GYRO_MAX_RATE, r));
}
