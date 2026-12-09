import { beforeAll, describe, expect, it } from 'vitest';
import { core } from '../src/lib/core';
import { loadCore } from './setup-core';
import { localize, localizedDefinitions, portFields, toolboxJson, parseParams, validName, type Catalog } from '../src/lib/blockly/catalog';
import type { Ports } from '../src/lib/types';

let cat: Catalog;
beforeAll(() => {
  loadCore();
  cat = core.catalog() as Catalog;
});

const P = (motors: string[], sensors: string[]) => ({ motors, sensors }) as unknown as Ports;

describe('block catalog (frontend side)', () => {
  it('localises every %{BKY_} reference in both languages', () => {
    for (const lang of ['zh-Hant', 'en'] as const) {
      const defs = localizedDefinitions(cat, lang);
      expect(defs.size).toBe(cat.blocks.length);
      expect(JSON.stringify([...defs.values()])).not.toContain('%{BKY_');
      expect(JSON.stringify(toolboxJson(cat, lang, P(['none', 'large', 'large', 'none'], ['touch', 'none', 'none', 'none'])))).not.toContain('%{BKY_');
    }
    expect(localize('a %{BKY_X} b %{BKY_Y}', { X: '1' })).toBe('a 1 b %{BKY_Y}');
    const motor = localizedDefinitions(cat, 'zh-Hant').get('ev3_motor_on_for')!;
    expect(String(motor.message0)).toContain('功率');
  });

  it('has a category for each kind of device, then the general ones, with names in both languages', () => {
    expect(cat.categories.map((c) => c.name['zh-Hant'])).toEqual(['大型馬達', '中型馬達', '雙馬達', '觸碰', '顏色', '超音波', '陀螺儀', '紅外線', '主機', '控制', '運算', '變數', '螢幕', '聲音', '我的積木']);
    expect(cat.categories.map((c) => c.name.en)).toEqual(['Large motor', 'Medium motor', 'Drive', 'Touch', 'Colour', 'Ultrasonic', 'Gyro', 'Infrared', 'Brick', 'Control', 'Operators', 'Variables', 'Display', 'Sound', 'My Blocks']);
  });

  it('defaults ports of toolbox blocks to the configured devices', () => {
    const roles = cat.ports;
    // motor on port A (medium) only
    const ports = P(['medium', 'none', 'none', 'none'], ['none', 'gyro', 'touch', 'none']);
    expect(portFields('ev3_motor_on', { PORT: 'B' }, roles.ev3_motor_on, ports)).toEqual({ PORT: 'A', KIND: 'MEDIUM' });
    // default port kept when a motor is configured there
    expect(portFields('ev3_motor_on', { PORT: 'B' }, roles.ev3_motor_on, P(['large', 'large', 'none', 'none'], ['none', 'none', 'none', 'none']))).toEqual({ PORT: 'B', KIND: 'LARGE' });
    expect(portFields('ev3_touch', undefined, roles.ev3_touch, ports)).toEqual({ PORT: '3' });
    expect(portFields('ev3_gyro', { PORT: '2' }, roles.ev3_gyro, ports)).toEqual({ PORT: '2' });
    expect(portFields('ev3_color', { PORT: '3' }, roles.ev3_color, ports)).toEqual({ PORT: '3' });
    expect(portFields('ev3_tank_on', { LEFT: 'B', RIGHT: 'C' }, roles.ev3_tank_on, P(['large', 'none', 'none', 'large'], ['none', 'none', 'none', 'none']))).toEqual({ LEFT: 'A', RIGHT: 'D' });
    // a block of the medium motor category stays medium and takes the port with a medium motor
    const mixed = P(['large', 'none', 'medium', 'none'], ['none', 'none', 'none', 'none']);
    expect(portFields('ev3_motor_on', { PORT: 'A', KIND: 'MEDIUM' }, roles.ev3_motor_on, mixed)).toEqual({ PORT: 'C', KIND: 'MEDIUM' });
    expect(portFields('ev3_motor_on', { PORT: 'B', KIND: 'LARGE' }, roles.ev3_motor_on, mixed)).toEqual({ PORT: 'A', KIND: 'LARGE' });
    expect(portFields('ev3_motor_on', { PORT: 'A', KIND: 'MEDIUM' }, roles.ev3_motor_on, P(['large', 'none', 'none', 'none'], ['none', 'none', 'none', 'none']))).toEqual({ PORT: 'A', KIND: 'MEDIUM' });
    expect(portFields('ev3_motor_read', { PORT: 'A' }, roles.ev3_motor_read, mixed, 'medium')).toEqual({ PORT: 'C' });
    expect(portFields('ev3_motor_read', { PORT: 'B' }, roles.ev3_motor_read, mixed, 'large')).toEqual({ PORT: 'A' });
    // nothing configured: catalog defaults stay
    expect(portFields('ev3_motor_on', { PORT: 'B' }, roles.ev3_motor_on, P(['none', 'none', 'none', 'none'], ['none', 'none', 'none', 'none']))).toEqual({ PORT: 'B' });
  });

  it('parses parameters and names like the Rust side', () => {
    expect(parseParams('')).toEqual([]);
    expect(parseParams('a, b: text，c：bool')).toEqual([
      { name: 'a', type: 'number' },
      { name: 'b', type: 'text' },
      { name: 'c', type: 'bool' },
    ]);
    expect(parseParams('a: list')).toBeNull();
    expect(validName('分數')).toBe(true);
    expect(validName('x_1')).toBe(true);
    expect(validName('1x')).toBe(false);
    expect(validName('a b')).toBe(false);
  });
});
