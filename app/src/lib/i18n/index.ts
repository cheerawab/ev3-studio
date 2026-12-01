// i18n table: every UI string goes through t(). Tables are split per part of the app so
// several people can add strings without touching the same file.
import type { Lang } from '../types';
import { core } from './core';
import { blocks } from './blocks';
import { sim } from './sim';
import { desktop } from './desktop';
import { menu } from './menu';

const tables = [core, blocks, sim, desktop, menu];

export const LANGS: Lang[] = ['zh-Hant', 'en'];

let current: Lang = 'zh-Hant';
const listeners = new Set<(l: Lang) => void>();

export function getLang(): Lang {
  return current;
}

export function setLang(l: Lang): void {
  if (l === current) return;
  current = l;
  for (const f of listeners) f(l);
}

/** Called whenever the language changes (Svelte components use `i18n.lang` from state instead). */
export function onLangChange(f: (l: Lang) => void): () => void {
  listeners.add(f);
  return () => listeners.delete(f);
}

/** Looks up `key` in the current (or given) language; `{name}` placeholders are replaced. */
export function t(key: string, args?: Record<string, string | number>, lang: Lang = current): string {
  let s: string | undefined;
  for (const tb of tables) {
    s = tb[lang][key];
    if (s !== undefined) break;
  }
  if (s === undefined) {
    for (const tb of tables) {
      s = tb['zh-Hant'][key];
      if (s !== undefined) break;
    }
  }
  if (s === undefined) s = key;
  if (args) for (const [k, v] of Object.entries(args)) s = s.split(`{${k}}`).join(String(v));
  return s;
}

/** All keys of all tables (for the completeness test). */
export function allKeys(lang: Lang): string[] {
  return tables.flatMap((tb) => Object.keys(tb[lang]));
}
