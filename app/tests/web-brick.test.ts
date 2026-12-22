// The web version's brick connection (WebHID) with the real WASM core and a pretend brick.
import { beforeAll, describe, expect, it } from 'vitest';
import { brickState } from '../src/lib/platform/brickState.svelte';
import { Packets, webBrick, type Hid, type SerialLike } from '../src/lib/platform/webBrick';
import { FakeBrick, FakeHid, FakeSerial, FakeSerialPort } from './fake-hid';
import { loadCore } from './setup-core';

beforeAll(loadCore);

async function connected() {
  const ev3 = new FakeBrick();
  const hid = new FakeHid([ev3]);
  const api = webBrick({ hid: hid as unknown as Hid })!;
  const info = await api.request!('usb');
  await api.connect(info!);
  return { ev3, hid, api };
}

it('a second page does not take a brick that is in use', async () => {
  const { api } = await connected();
  const other = webBrick({ hid: new FakeHid([new FakeBrick()]) as unknown as Hid })!;
  await expect(other.connect((await other.request!('usb'))!)).rejects.toMatchObject({ code: 'other_tab' });
  expect((await api.ports())!.motors.length).toBe(4); // the first one goes on (brickState is shared in this test only)
  await api.disconnect();
});

describe('packets', () => {
  it('cuts a byte stream, and ignores the filling of USB reports', () => {
    const s = new Packets(false);
    expect(s.push(new Uint8Array([3, 0, 1]))).toEqual([]);
    expect(s.push(new Uint8Array([2, 3, 1, 0, 9, 1])).map((p) => [...p])).toEqual([[3, 0, 1, 2, 3], [1, 0, 9]]);
    const u = new Packets(true);
    expect(u.push(new Uint8Array([1, 0, 7, 0, 0, 5, 5])).map((p) => [...p])).toEqual([[1, 0, 7]]);
    expect(u.push(new Uint8Array([1, 0, 8, 0])).map((p) => [...p])).toEqual([[1, 0, 8]]);
  });
});

describe('web brick', () => {
  it('is not there without WebHID and Web Serial', () => {
    expect(webBrick({})).toBeNull();
  });

  it('asks for a brick, connects, downloads and runs', async () => {
    const { ev3, api } = await connected();
    expect(api.ask).toEqual(['usb']);
    expect(brickState.connected).toBe(true);
    expect((await api.scan()).map((b) => b.kind)).toEqual(['usb']);
    const rbf = new Uint8Array(5000).map((_, i) => i % 251);
    rbf.set([0x4c, 0x45, 0x47, 0x4f]);
    ev3.direct = [];
    const going = api.downloadAndRun('Demo', 'game', rbf, true);
    expect(await api.ports(), 'the live view does not wait for a download').toBeNull();
    expect(await going).toBe('../prjs/Demo/game.rbf');
    expect(new Uint8Array(ev3.files.get('../prjs/Demo/game.rbf')!)).toEqual(rbf);
    expect(ev3.direct).toEqual([0x02, 0x3a]); // PROGRAM_STOP; then the load-and-start command (it clears its result first)
    expect(new Set(ev3.reports)).toEqual(new Set([0, 1024]));
    expect((await api.ports())!.sensors.length).toBe(4);
    await api.disconnect();
    expect(brickState.connected).toBe(false);
    expect(ev3.opened).toBe(false);
  });

  it('notices a pulled cable while waiting for an answer', async () => {
    const { ev3, hid, api } = await connected();
    ev3.silent = true;
    const p = api.stop();
    setTimeout(() => hid.unplug(ev3), 5);
    await expect(p).rejects.toMatchObject({ code: 'link_lost' });
    expect(brickState.connected).toBe(false);
    await expect(api.stop()).rejects.toMatchObject({ code: 'not_connected' });
  });

  it('passes on what the core refuses', async () => {
    const { api } = await connected();
    await expect(api.downloadAndRun('釣魚', 'x', new Uint8Array(4), true)).rejects.toMatchObject({ code: 'name_char' });
    expect(brickState.connected).toBe(true);
    await api.disconnect();
  });

  it('works over Bluetooth alone (Android): download, disconnect, connect again, loss', async () => {
    const ev3 = new FakeBrick();
    const port = new FakeSerialPort(ev3);
    const api = webBrick({ serial: new FakeSerial(port) as unknown as SerialLike })!;
    expect(api.ask).toEqual(['serial']);
    const info = (await api.request!('serial'))!;
    await api.connect(info);
    const rbf = new Uint8Array(3000).map((_, i) => i % 13);
    rbf.set([0x4c, 0x45, 0x47, 0x4f]);
    await api.downloadAndRun('Demo', 'bt', rbf, true);
    expect(new Uint8Array(ev3.files.get('../prjs/Demo/bt.rbf')!)).toEqual(rbf);
    await api.disconnect();
    expect(ev3.opened, 'the port was really closed').toBe(false);
    await api.connect((await api.scan())[0]);
    expect(brickState.connected).toBe(true);
    ev3.silent = true;
    const p = api.stop();
    setTimeout(() => port.lose(), 5);
    await expect(p).rejects.toMatchObject({ code: 'link_lost' });
    expect(brickState.connected).toBe(false);
  });
});
