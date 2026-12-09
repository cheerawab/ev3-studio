// Incremental workspace update: turns the current Blockly workspace into a new serialized
// workspace by replacing only the subtrees that changed (compared without block ids). Rebuilding
// all blocks of a large program costs 100–250 ms; a typical text edit changes a few blocks.
//
// Result: `alias` maps ids of the new document to the ids of the blocks that now represent them
// (kept blocks keep their old ids; created blocks may get fresh ids when an id is taken).
import * as Blockly from 'blockly/core';

type State = Blockly.serialization.blocks.State;
type InputState = { shadow?: State; block?: State };

// ---- structural hashes (ids and positions ignored) ------------------------------------------------

const hashes = new WeakMap<object, string>();

function fnv(s: string, h = 0x811c9dc5): number {
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h;
}

/** JSON with sorted object keys (Blockly and serde order keys differently). */
export function stable(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(stable).join(',')}]`;
  if (v && typeof v === 'object') {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o)
      .filter((k) => o[k] !== undefined)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${stable(o[k])}`)
      .join(',')}}`;
  }
  return JSON.stringify(v ?? null);
}

/** Own content of a block (type, fields, extra state, icons, inline/collapsed flags). */
export function ownKey(s: State): string {
  return stable([s.type, s.fields ?? null, s.extraState ?? null, s.icons ?? null, s.inline ?? null, s.collapsed ?? null, s.enabled ?? null]);
}

/** Hash of a block with its inputs and next chain. */
export function hashOf(s: State | undefined | null): string {
  if (!s) return '-';
  const memo = hashes.get(s);
  if (memo) return memo;
  let parts = ownKey(s);
  const inputs = (s.inputs ?? {}) as Record<string, InputState>;
  for (const name of Object.keys(inputs).sort()) {
    parts += `|${name}:${hashOf(inputs[name].shadow)}/${hashOf(inputs[name].block)}`;
  }
  parts += `>${hashOf(s.next?.block)}`;
  // two 32-bit hashes of the (short) composed string
  const h = `${fnv(parts).toString(36)}${fnv(parts, 0x01234567).toString(36)}${parts.length.toString(36)}`;
  hashes.set(s, h);
  return h;
}

/** Hash of a block without its next chain. */
function hashNoNext(s: State): string {
  return hashOf({ ...s, next: undefined, id: undefined } as State);
}

/** The statement chain starting at `s` (following `next`). */
function chainOf(s: State | undefined | null): State[] {
  const out: State[] = [];
  for (let b = s; b; b = b.next?.block) out.push(b);
  return out;
}

function withoutNext(s: State): State {
  const c = { ...s };
  delete c.next;
  return c;
}

/** `nodes` linked as one chain (copies; the last one has no next). */
function linkChain(nodes: State[]): State | null {
  let next: State | null = null;
  for (let i = nodes.length - 1; i >= 0; i--) {
    const c: State = withoutNext(nodes[i]);
    if (next) c.next = { block: next };
    next = c;
  }
  return next;
}

export class Patcher {
  readonly alias = new Map<string, string>();
  created = 0;
  removed = 0;

  constructor(private ws: Blockly.WorkspaceSvg) {}

  /** Records aliases for an unchanged subtree (old state and new state have the same structure). */
  private aliasTree(oldS: State | undefined, newS: State | undefined): void {
    if (!oldS || !newS) return;
    if (newS.id && oldS.id && newS.id !== oldS.id) this.alias.set(newS.id, oldS.id);
    const oi = (oldS.inputs ?? {}) as Record<string, InputState>;
    const ni = (newS.inputs ?? {}) as Record<string, InputState>;
    for (const k of Object.keys(ni)) {
      this.aliasTree(oi[k]?.shadow, ni[k].shadow);
      this.aliasTree(oi[k]?.block, ni[k].block);
    }
    this.aliasTree(oldS.next?.block, newS.next?.block);
  }

  /** Records aliases from a freshly created block to the state it was created from. */
  private aliasCreated(b: Blockly.Block | null, s: State | undefined): void {
    if (!b || !s) return;
    if (s.id && s.id !== b.id) this.alias.set(s.id, b.id);
    const ni = (s.inputs ?? {}) as Record<string, InputState>;
    for (const [k, st] of Object.entries(ni)) {
      const target = b.getInput(k)?.connection?.targetBlock() ?? null;
      if (st.block) this.aliasCreated(target, st.block);
      else if (st.shadow) this.aliasCreated(target, st.shadow);
    }
    if (s.next?.block) this.aliasCreated(b.getNextBlock(), s.next.block);
  }

  private block(id: string | undefined): Blockly.BlockSvg {
    const b = id ? (this.ws.getBlockById(id) as Blockly.BlockSvg | null) : null;
    if (!b) throw new Error(`patch: block ${id} not found`);
    return b;
  }

  private append(s: State): Blockly.BlockSvg {
    const b = Blockly.serialization.blocks.append(s, this.ws, { recordUndo: false }) as Blockly.BlockSvg;
    this.aliasCreated(b, s);
    this.created++;
    return b;
  }

  /** Makes the statement chain at `conn` (old states `oldC`) equal to `newC`. */
  patchChain(conn: Blockly.Connection, oldC: State[], newC: State[]): void {
    const oh = oldC.map(hashNoNext);
    const nh = newC.map(hashNoNext);
    let p = 0;
    while (p < oldC.length && p < newC.length && oh[p] === nh[p]) {
      this.aliasTree(withoutNext(oldC[p]), withoutNext(newC[p]));
      p++;
    }
    let s = 0;
    while (s < oldC.length - p && s < newC.length - p && oh[oldC.length - 1 - s] === nh[newC.length - 1 - s]) {
      this.aliasTree(withoutNext(oldC[oldC.length - 1 - s]), withoutNext(newC[newC.length - 1 - s]));
      s++;
    }
    const oldMid = oldC.slice(p, oldC.length - s);
    const newMid = newC.slice(p, newC.length - s);
    // same length and the same kinds of blocks: patch each one in place
    if (oldMid.length === newMid.length && oldMid.every((o, i) => o.type === newMid[i].type && stable(o.extraState ?? null) === stable(newMid[i].extraState ?? null))) {
      oldMid.forEach((o, i) => this.patchBlock(o, newMid[i]));
      return;
    }
    // otherwise replace the middle part
    for (const o of oldMid) {
      const b = this.block(o.id);
      b.unplug(true);
      b.dispose(false);
      this.removed++;
    }
    const chain = linkChain(newMid);
    if (!chain) return;
    const prevConn = p === 0 ? conn : this.block(oldC[p - 1].id).nextConnection;
    const nb = this.append(chain);
    if (prevConn && nb.previousConnection) prevConn.connect(nb.previousConnection);
  }

  /** Makes the block of `o` equal to `n` (same type and extra state). */
  patchBlock(o: State, n: State): void {
    const b = this.block(o.id);
    if (n.id && n.id !== b.id) this.alias.set(n.id, b.id);
    // fields
    const of = (o.fields ?? {}) as Record<string, unknown>;
    const nf = (n.fields ?? {}) as Record<string, unknown>;
    for (const [k, v] of Object.entries(nf)) {
      if (stable(of[k]) !== stable(v)) b.setFieldValue(v as string, k);
    }
    if (Boolean(o.collapsed) !== Boolean(n.collapsed)) (b as Blockly.BlockSvg).setCollapsed(Boolean(n.collapsed));
    // comment icon
    if (stable(o.icons ?? null) !== stable(n.icons ?? null)) {
      const text = (n.icons as { comment?: { text?: string } } | undefined)?.comment?.text;
      b.setCommentText(text ?? null);
    }
    // inputs
    const oi = (o.inputs ?? {}) as Record<string, InputState>;
    const ni = (n.inputs ?? {}) as Record<string, InputState>;
    const names = new Set([...Object.keys(oi), ...Object.keys(ni)]);
    for (const name of names) {
      const input = b.getInput(name);
      const conn = input?.connection;
      if (!conn) continue;
      const os = oi[name] ?? {};
      const ns = ni[name] ?? {};
      if (conn.type === Blockly.ConnectionType.NEXT_STATEMENT) {
        this.patchChain(conn, chainOf(os.block), chainOf(ns.block));
        continue;
      }
      // value input
      if (hashOf(os.shadow) === hashOf(ns.shadow) && hashOf(os.block) === hashOf(ns.block)) {
        this.aliasTree(os.shadow, ns.shadow);
        this.aliasTree(os.block, ns.block);
        continue;
      }
      if (os.block && ns.block && os.block.type === ns.block.type && stable(os.block.extraState ?? null) === stable(ns.block.extraState ?? null) && hashOf(os.shadow) === hashOf(ns.shadow)) {
        this.aliasTree(os.shadow, ns.shadow);
        this.patchBlock(os.block, ns.block);
        continue;
      }
      if (!os.block && !ns.block && os.shadow && ns.shadow && os.shadow.type === ns.shadow.type) {
        // a literal changed: patch the shadow in place
        this.patchBlock(os.shadow, ns.shadow);
        continue;
      }
      const target = conn.targetBlock();
      if (target && !target.isShadow()) {
        target.dispose(false);
        this.removed++;
      }
      conn.setShadowState(ns.shadow ?? null);
      if (ns.shadow) this.aliasCreated(conn.targetBlock(), ns.shadow);
      if (ns.block) {
        const nb = this.append(ns.block);
        if (nb.outputConnection) conn.connect(nb.outputConnection);
      }
    }
  }

  /** Top-level stacks: matched by kind (vars / main / thread index / def name); others replaced. */
  patchWorkspace(oldTops: State[], newTops: State[]): void {
    const key = (s: State, i: number) => {
      if (s.type === 'ev3_def') return `def:${(s.fields as Record<string, unknown> | undefined)?.NAME ?? ''}`;
      if (s.type === 'ev3_thread') return `thread:${i}`;
      return s.type;
    };
    const keyed = (tops: State[]) => {
      const m = new Map<string, State>();
      let t = 0;
      for (const s of tops) {
        const k = key(s, s.type === 'ev3_thread' ? t++ : 0);
        if (!m.has(k)) m.set(k, s);
        else m.set(`${k}#${m.size}`, s);
      }
      return m;
    };
    const om = keyed(oldTops);
    const nm = keyed(newTops);
    for (const [k, o] of om) {
      if (!nm.has(k)) {
        this.block(o.id).dispose(false);
        this.removed++;
      }
    }
    for (const [k, n] of nm) {
      const o = om.get(k);
      if (!o) {
        this.append(n);
        continue;
      }
      if (hashOf({ ...o, x: undefined, y: undefined } as State) === hashOf({ ...n, x: undefined, y: undefined } as State)) {
        this.aliasTree(o, n);
        continue;
      }
      if (ownKey(o) !== ownKey(n)) {
        this.block(o.id).dispose(false);
        this.removed++;
        this.append(n);
        continue;
      }
      const b = this.block(o.id);
      if (n.id && n.id !== b.id) this.alias.set(n.id, b.id);
      if (b.nextConnection) this.patchChain(b.nextConnection, chainOf(o.next?.block), chainOf(n.next?.block));
    }
  }
}
