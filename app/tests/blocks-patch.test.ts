// @vitest-environment jsdom
// Incremental block updates (lib/blockly/patch.ts): after patching workspace A into document B,
// the workspace must convert back to exactly the text of B, and every id of B must resolve.
import { beforeAll, describe, expect, it } from 'vitest';
import * as Blockly from 'blockly/core';
import { core } from '../src/lib/core';
import { loadCore, example } from './setup-core';
import { registerCatalog, setDefinitions, withPermissiveChecks, WARNING_ICON_URI } from '../src/lib/blockly/register';
import { localizedDefinitions, type Catalog } from '../src/lib/blockly/catalog';
import { Patcher } from '../src/lib/blockly/patch';
import type { BlocksDoc } from '../src/lib/types';

type State = Blockly.serialization.blocks.State;

beforeAll(() => {
  loadCore();
  const c = core.catalog() as Catalog;
  setDefinitions(localizedDefinitions(c, 'en'));
  registerCatalog(c);
});

function doc(text: string): BlocksDoc {
  const r = core.textToBlocks(text, null, 'en');
  if (!r.doc) throw new Error('does not parse: ' + JSON.stringify(r.diagnostics));
  return r.doc;
}

function tops(d: unknown): State[] {
  return ((d as { blocks?: { blocks?: State[] } }).blocks?.blocks ?? []) as State[];
}

function ids(s: State | undefined, out: string[] = []): string[] {
  if (!s) return out;
  if (s.id) out.push(s.id);
  for (const inp of Object.values((s.inputs ?? {}) as Record<string, { shadow?: State; block?: State }>)) {
    ids(inp.shadow, out);
    ids(inp.block, out);
  }
  ids(s.next?.block, out);
  return out;
}

function patchAndCheck(a: string, b: string): { created: number; removed: number } {
  const ws = new Blockly.Workspace();
  try {
    const da = doc(a);
    withPermissiveChecks(() => Blockly.serialization.workspaces.load(da.workspace as never, ws, { recordUndo: false }));
    const db = doc(b);
    const before = Blockly.serialization.workspaces.save(ws);
    const p = new Patcher(ws as unknown as Blockly.WorkspaceSvg);
    withPermissiveChecks(() => p.patchWorkspace(tops(before), tops(db.workspace)));
    const after = { name: db.name, trailing_comments: db.trailing_comments, workspace: Blockly.serialization.workspaces.save(ws) };
    const text = core.blocksToText(after, 'en').text;
    expect(text).toBe(core.format(b, 'en').text);
    for (const t of tops(db.workspace)) {
      for (const id of ids(t)) expect(ws.getBlockById(p.alias.get(id) ?? id), `id ${id}`).not.toBeNull();
    }
    return { created: p.created, removed: p.removed };
  } finally {
    ws.dispose();
  }
}

describe('incremental block update', () => {
  const fishing = example('fishing');
  it('changes a literal in place', () => {
    const r = patchAndCheck(fishing, fishing.replace('wait 0.04', 'wait 0.05'));
    expect(r).toEqual({ created: 0, removed: 0 });
  });
  it('inserts and deletes statements inside a loop', () => {
    const ins = fishing.replace('        frames = frames + 1\n', '        frames = frames + 1\n        sound.tone(440, 0.1)\n');
    const r = patchAndCheck(fishing, ins);
    expect(r.created).toBeLessThan(10);
    patchAndCheck(ins, fishing);
    patchAndCheck(fishing, fishing.replace('        landed = False\n', ''));
  });
  it('replaces conditions and expressions', () => {
    patchAndCheck(fishing, fishing.replace('if fs == 0:', 'if fs == 0 and not landed:'));
    patchAndCheck(fishing, fishing.replace('d1 = min(max(motor.B.degrees / 3, 0), 100)', 'd1 = motor.B.degrees'));
  });
  it('renames variables and changes block parameters and comments', () => {
    patchAndCheck(fishing, fishing.replaceAll('sc1', 'score1'));
    patchAndCheck(fishing, fishing.replace('def new_fish():', 'def new_fish(n):').replace('            new_fish()', '            new_fish(3)'));
    patchAndCheck(fishing, fishing.replace('# new fish from a random side', '# a new fish'));
    patchAndCheck(fishing, fishing.replace('var fx = -12', 'var fx = -12\nvar extra = "x"'));
  });
  it('handles unrelated programs, threads and empty programs', () => {
    patchAndCheck(example('dino'), fishing);
    patchAndCheck(fishing, example('hello'));
    patchAndCheck(example('hello'), '');
    patchAndCheck('', example('motor_touch'));
    patchAndCheck(example('motor_touch'), 'thread:\n    wait 1\n' + example('motor_touch'));
    patchAndCheck('thread:\n    wait 1\nthread:\n    wait 2\n', 'thread:\n    wait 2\n');
  });
});

describe('collapsed stacks', () => {
  it('are kept in the layout, come back in the blocks, and follow an incremental update', () => {
    const src = example('fishing');
    const open = core.textToBlocks(src, null, 'en').doc!;
    const ws = new Blockly.Workspace();
    try {
      withPermissiveChecks(() => Blockly.serialization.workspaces.load(open.workspace as never, ws, { recordUndo: false }));
      const main = ws.getBlocksByType('ev3_main', false)[0];
      main.setCollapsed(true);
      const saved = { name: open.name, trailing_comments: open.trailing_comments, workspace: Blockly.serialization.workspaces.save(ws) };
      const r = core.blocksToText(saved, 'en');
      expect(r.layout.collapsed).toEqual(['main']);
      expect(r.text).toBe(core.format(src, 'en').text); // the program text does not change

      // text -> blocks with that layout: the head is collapsed again
      const folded = core.textToBlocks(r.text!, r.layout, 'en').doc!;
      expect(tops(folded.workspace).filter((t) => t.collapsed).map((t) => t.type)).toEqual(['ev3_main']);

      // an update from the layout without it opens the stack (only its head may be made anew)
      const p = new Patcher(ws as unknown as Blockly.WorkspaceSvg);
      const plain = core.textToBlocks(r.text!, { stacks: r.layout.stacks }, 'en').doc!;
      withPermissiveChecks(() => p.patchWorkspace(tops(Blockly.serialization.workspaces.save(ws)), tops(plain.workspace)));
      expect(ws.getBlocksByType('ev3_main', false)[0].isCollapsed()).toBe(false);
      expect(p.created).toBeLessThanOrEqual(1);
      const p2 = new Patcher(ws as unknown as Blockly.WorkspaceSvg);
      withPermissiveChecks(() => p2.patchWorkspace(tops(Blockly.serialization.workspaces.save(ws)), tops(folded.workspace)));
      expect(ws.getBlocksByType('ev3_main', false)[0].isCollapsed()).toBe(true);
    } finally {
      ws.dispose();
    }
  });
});

describe('unsupported EV3-G block', () => {
  it('shows the Lucide warning icon in front of a plain-text label', () => {
    const ws = new Blockly.Workspace();
    try {
      const b = ws.newBlock('ev3_unsupported');
      const fields = b.inputList[0].fieldRow;
      expect(fields[0]).toBeInstanceOf(Blockly.FieldImage);
      expect(fields[0].getValue()).toBe(WARNING_ICON_URI);
      const label = fields.slice(1).map((f) => f.getText()).join(' ');
      expect(label).toContain('EV3-G block (cannot run)');
      // the icon is an image field; nothing of it is serialized
      expect(JSON.stringify(Blockly.serialization.blocks.save(b))).not.toContain('svg');
    } finally {
      ws.dispose();
    }
  });
});
