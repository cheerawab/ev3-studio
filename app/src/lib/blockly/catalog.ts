// The block catalog produced by ev3-blocks (Rust): types, localisation and port defaults.
// Pure functions (no Blockly, no DOM) so they can be unit-tested in Node.
import type { Lang, Ports } from '../types';

export interface BlockStyle {
  colourPrimary: string;
  colourSecondary: string;
  colourTertiary: string;
  hat?: string;
}

export type Json = Record<string, unknown>;

export interface ToolboxBlock {
  kind: 'block';
  type: string;
  fields?: Record<string, unknown>;
  inputs?: Record<string, unknown>;
  extraState?: unknown;
}

export interface ToolboxSep {
  kind: 'sep';
  gap?: string;
}

export interface Category {
  id: string;
  nameKey: string;
  name: Record<Lang, string>;
  style: string;
  colour: string;
  custom: string | null;
  contents: (ToolboxBlock | ToolboxSep)[];
}

export interface PortRole {
  field: string;
  role: 'motor' | 'left' | 'right' | 'sensor';
  kindField?: string | null;
  device?: string;
}

export interface Catalog {
  version: number;
  styles: Record<string, BlockStyle>;
  categories: Category[];
  blocks: Json[];
  templates: Record<string, ToolboxBlock>;
  ports: Record<string, PortRole[]>;
  messages: Record<Lang, Record<string, string>>;
}

const REF = /%\{BKY_([A-Za-z0-9_]+)\}/g;

/** Replaces every `%{BKY_KEY}` in the strings of `v` (deep copy). Unknown keys stay unchanged. */
export function localize<T>(v: T, msgs: Record<string, string>): T {
  if (typeof v === 'string') {
    return v.replace(REF, (m, k: string) => (msgs[k] !== undefined ? msgs[k] : m)) as T;
  }
  if (Array.isArray(v)) return v.map((x) => localize(x, msgs)) as T;
  if (v && typeof v === 'object') {
    const o: Json = {};
    for (const [k, x] of Object.entries(v as Json)) o[k] = localize(x, msgs);
    return o as T;
  }
  return v;
}

/** Localised Blockly JSON definitions by block type. */
export function localizedDefinitions(c: Catalog, lang: Lang): Map<string, Json> {
  const msgs = c.messages[lang] ?? c.messages['zh-Hant'];
  const m = new Map<string, Json>();
  for (const d of c.blocks) m.set(d.type as string, localize(d, msgs));
  return m;
}

const MOTOR_LETTERS = ['A', 'B', 'C', 'D'];

/**
 * Field values of a toolbox block adapted to the configured ports: a motor block uses its default
 * port if a motor is configured there, otherwise the first configured motor (and its kind); a
 * motor block that names its kind (the large / medium motor categories) keeps that kind and takes
 * a port with such a motor;
 * tank/steer use the first two configured motors; a sensor block uses the first port with that
 * sensor. Without a matching device the catalog default stays.
 */
export function portFields(
  type: string,
  fields: Record<string, unknown> | undefined,
  roles: PortRole[] | undefined,
  ports: Ports,
  /** the motor kind of the category the block sits in (for motor blocks that do not name a kind) */
  prefer?: 'large' | 'medium',
): Record<string, unknown> | undefined {
  if (!roles || roles.length === 0) return fields;
  const out: Record<string, unknown> = { ...(fields ?? {}) };
  const motors = MOTOR_LETTERS.filter((_, i) => ports.motors[i] !== 'none');
  const large = MOTOR_LETTERS.filter((_, i) => ports.motors[i] === 'large');
  for (const r of roles) {
    const cur = typeof out[r.field] === 'string' ? (out[r.field] as string) : undefined;
    if (r.role === 'motor') {
      const want = r.kindField && typeof out[r.kindField] === 'string' ? (out[r.kindField] as string) : undefined;
      if (want) {
        const dev = want === 'MEDIUM' ? 'medium' : 'large';
        const same = MOTOR_LETTERS.filter((_, i) => ports.motors[i] === dev);
        if (same.length) out[r.field] = cur && same.includes(cur) ? cur : same[0];
        continue;
      }
      const liked = prefer ? MOTOR_LETTERS.filter((_, i) => ports.motors[i] === prefer) : [];
      const pool = liked.length ? liked : motors;
      const port = cur && pool.includes(cur) ? cur : pool[0];
      if (!port) continue;
      out[r.field] = port;
      if (r.kindField) out[r.kindField] = ports.motors[MOTOR_LETTERS.indexOf(port)] === 'medium' ? 'MEDIUM' : 'LARGE';
    } else if (r.role === 'left' || r.role === 'right') {
      const pool = large.length >= 2 ? large : motors;
      if (pool.length < 2) continue;
      out[r.field] = r.role === 'left' ? pool[0] : pool[1];
    } else if (r.role === 'sensor' && r.device) {
      const idx = ports.sensors.findIndex((d) => d === r.device);
      if (idx < 0) continue;
      if (cur && ports.sensors[Number(cur) - 1] === r.device) continue;
      out[r.field] = String(idx + 1);
    }
  }
  return out;
}

/** Toolbox JSON (category toolbox) for the language and ports. */
export function toolboxJson(c: Catalog, lang: Lang, ports: Ports): Json {
  const msgs = c.messages[lang] ?? c.messages['zh-Hant'];
  return {
    kind: 'categoryToolbox',
    contents: c.categories.map((cat) => {
      const base: Json = { kind: 'category', name: cat.name[lang] ?? cat.name['zh-Hant'], categorystyle: cat.id, toolboxitemid: cat.id };
      if (cat.custom) return { ...base, custom: cat.custom };
      return {
        ...base,
        contents: cat.contents.map((it) => {
          if (it.kind !== 'block') return it;
          const b = localize(it, msgs);
          const f = portFields(b.type, b.fields, c.ports[b.type], ports, cat.id === 'motor_medium' ? 'medium' : cat.id === 'motor_large' ? 'large' : undefined);
          return f ? { ...b, fields: f } : b;
        }),
      };
    }),
  };
}

/** Parses the def block's parameter text (`a, b: text, c: bool`), like ev3-blocks does. */
export function parseParams(s: string): { name: string; type: 'number' | 'text' | 'bool' }[] | null {
  const t = s.replace(/，/g, ',').replace(/：/g, ':').trim();
  if (!t) return [];
  const out: { name: string; type: 'number' | 'text' | 'bool' }[] = [];
  for (const part of t.split(',')) {
    const [n, ty] = part.includes(':') ? part.split(':', 2).map((x) => x.trim()) : [part.trim(), 'number'];
    const type = ty === 'number' || ty === '數字' ? 'number' : ty === 'text' || ty === '文字' ? 'text' : ty === 'bool' || ty === '真假值' || ty === '是非' ? 'bool' : null;
    if (!n || !type) return null;
    out.push({ name: n, type });
  }
  return out;
}

/** Names usable for variables and blocks (letters incl. CJK, digits, _; not starting with a digit). */
export function validName(s: string): boolean {
  return /^[\p{L}_][\p{L}\p{N}_]*$/u.test(s);
}
