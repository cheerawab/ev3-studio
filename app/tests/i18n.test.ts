import { describe, expect, it } from 'vitest';
import { allKeys, t, setLang } from '../src/lib/i18n';

describe('i18n tables', () => {
  it('every key exists in zh-Hant and English', () => {
    const zh = new Set(allKeys('zh-Hant'));
    const en = new Set(allKeys('en'));
    expect([...zh].filter((k) => !en.has(k))).toEqual([]);
    expect([...en].filter((k) => !zh.has(k))).toEqual([]);
  });
  it('translates with placeholders and falls back to the key', () => {
    setLang('zh-Hant');
    expect(t('tb.run')).toBe('模擬');
    expect(t('msg.opened', { name: 'a.ev3s', ms: 5 })).toContain('a.ev3s');
    setLang('en');
    expect(t('tb.run')).toBe('Simulate');
    expect(t('no.such.key')).toBe('no.such.key');
    setLang('zh-Hant');
  });
});
