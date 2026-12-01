import { describe, expect, it } from 'vitest';
import type { SoundEvent } from '../src/lib/core';
import { FILE_BLIP_HZ, FILE_BLIP_S, MAX_GAIN, SOUND_LATENCY, SoundScheduler, volumeGain, type ToneSink } from '../src/lib/sim/sound';

class FakeSink implements ToneSink {
  time = 10;
  next = 1;
  log: (['start', number, number, number, number] | ['stop', number, number])[] = [];
  startTone(frequency: number, gain: number, at: number): number {
    const id = this.next++;
    this.log.push(['start', id, frequency, gain, at]);
    return id;
  }
  stopTone(id: number, at: number): void {
    this.log.push(['stop', id, at]);
  }
}

const tone = (time: number, frequency: number, duration_ms: number, volume = 100): SoundEvent => ({
  time,
  kind: 'Tone',
  frequency,
  duration_ms,
  volume,
});
const brk = (time: number): SoundEvent => ({ time, kind: 'Break', frequency: 0, duration_ms: 0, volume: 0 });

function setup() {
  const sink = new FakeSink();
  let unlocked = 0;
  const s = new SoundScheduler(
    () => sink,
    () => unlocked++,
  );
  return { sink, s, unlocked: () => unlocked };
}

describe('sound scheduler', () => {
  it('plays a tone with a duration', () => {
    const { sink, s } = setup();
    s.handle([tone(1.0, 1200, 100, 70)], true);
    const at = 10 + SOUND_LATENCY;
    expect(sink.log).toHaveLength(2);
    expect(sink.log[0]).toEqual(['start', 1, 1200, volumeGain(70), at]);
    expect(sink.log[1][0]).toBe('stop');
    expect(sink.log[1][2]).toBeCloseTo(at + 0.1);
    expect(volumeGain(100)).toBe(MAX_GAIN);
    expect(volumeGain(150)).toBe(MAX_GAIN);
    expect(volumeGain(-3)).toBe(0);
  });

  it('keeps a duration-0 tone until BREAK', () => {
    const { sink, s } = setup();
    s.handle([tone(2.0, 440, 0)], true);
    expect(sink.log).toEqual([['start', 1, 440, MAX_GAIN, 10 + SOUND_LATENCY]]);
    expect(s.playing).toBe(true);
    sink.time = 11;
    s.handle([brk(3.0)], true);
    expect(sink.log[1]).toEqual(['stop', 1, 11 + SOUND_LATENCY]);
    expect(s.playing).toBe(false);
  });

  it('a new tone replaces the playing one; events of one frame keep their spacing', () => {
    const { sink, s } = setup();
    s.handle([tone(5.0, 440, 0), tone(5.25, 660, 500)], true);
    const at = 10 + SOUND_LATENCY;
    expect(sink.log[0]).toEqual(['start', 1, 440, MAX_GAIN, at]);
    expect(sink.log[1][0]).toBe('stop');
    expect(sink.log[1][1]).toBe(1);
    expect(sink.log[1][2]).toBeCloseTo(at + 0.25);
    expect(sink.log[2][0]).toBe('start');
    expect(sink.log[2][4]).toBeCloseTo(at + 0.25);
    expect(sink.log[3][2]).toBeCloseTo(at + 0.75);
  });

  it('does not stop a tone that already ended', () => {
    const { sink, s } = setup();
    s.handle([tone(1, 500, 50)], true);
    sink.time = 12;
    s.handle([brk(3)], true);
    s.silence();
    expect(sink.log.filter((e) => e[0] === 'stop')).toHaveLength(1);
  });

  it('silences when sound is switched off', () => {
    const { sink, s } = setup();
    s.handle([tone(1, 500, 0)], true);
    sink.time = 10.5;
    s.handle([], false);
    expect(sink.log[1]).toEqual(['stop', 1, 10.5]);
    s.handle([tone(2, 500, 0)], false);
    expect(sink.log).toHaveLength(2);
  });

  it('ignores volume 0 and plays a blip for sound files', () => {
    const { sink, s } = setup();
    s.handle([tone(1, 500, 100, 0)], true);
    expect(sink.log).toHaveLength(0);
    s.handle([{ time: 2, kind: 'File', frequency: 0, duration_ms: 0, volume: 100 }], true);
    expect(sink.log[0][0]).toBe('start');
    expect(sink.log[0][2]).toBe(FILE_BLIP_HZ);
    expect(sink.log[1][2]).toBeCloseTo(10 + SOUND_LATENCY + FILE_BLIP_S);
  });

  it('does nothing without an audio sink and forwards unlock', () => {
    const s = new SoundScheduler(() => null);
    expect(() => s.handle([tone(1, 440, 0)], true)).not.toThrow();
    expect(() => s.silence()).not.toThrow();
    const t = setup();
    t.s.unlock();
    expect(t.unlocked()).toBe(1);
  });
});
