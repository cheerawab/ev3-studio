// Connects by itself when the search finds exactly one EV3: at start-up, when the connect dialog
// searches, and when a download is asked for without a connection.
import type { BrickApi, BrickInfo } from './types';

/**
 * The brick to connect to without asking, or null. USB and WiFi entries are EV3 bricks for
 * certain (the search identified them); a serial port can be any Bluetooth device, so it only
 * counts when nothing else was found and exactly one port carries "EV3" in its name.
 */
export function onlyBrick(found: BrickInfo[]): BrickInfo | null {
  const sure = found.filter((b) => b.kind === 'usb' || b.kind === 'wifi');
  if (sure.length === 1) return sure[0];
  if (sure.length > 1) return null;
  const serial = found.filter((b) => b.kind === 'serial' && /ev3/i.test(`${b.name} ${b.id}`));
  return serial.length === 1 ? serial[0] : null;
}

function loadOn(): boolean {
  try {
    return localStorage.getItem('ev3studio.autoconnect') !== '0';
  } catch {
    return true;
  }
}

export const auto = $state({
  /** the user's switch */
  on: loadOn(),
  /** a search of this module is running */
  searching: false,
});

export function setAutoConnect(on: boolean): void {
  auto.on = on;
  try {
    localStorage.setItem('ev3studio.autoconnect', on ? '1' : '0');
  } catch {
    /* ignore */
  }
}

/** Connects to `found`'s only EV3 if there is exactly one. Returns its name, or null. */
export async function connectIfOnly(brick: BrickApi, found: BrickInfo[]): Promise<string | null> {
  if (!auto.on) return null;
  const b = onlyBrick(found);
  if (!b) return null;
  const r = await brick.connect(b);
  return r.name || b.name;
}

let running: Promise<string | null> | null = null;

/**
 * Searches and connects to the only EV3. Null = nothing done (switched off, already connected,
 * none or several found, or the connection failed: the dialog is the place for errors).
 */
export function autoConnect(brick: BrickApi | null): Promise<string | null> {
  if (!brick || !auto.on) return Promise.resolve(null);
  if (running) return running;
  auto.searching = true;
  running = (async () => {
    try {
      const st = await brick.status();
      if (st.connected) return null;
      return await connectIfOnly(brick, await brick.scan());
    } catch {
      return null;
    } finally {
      auto.searching = false;
      running = null;
    }
  })();
  return running;
}
