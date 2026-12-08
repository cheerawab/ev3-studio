// Blocks that are off the screen are not painted.
//
// Blockly keeps every block in the SVG, and the browser paints all of them again for each step of
// a pan or a zoom: with a big program (Fish Duel DX is about 6,300 blocks = 55,000 SVG elements)
// that is 70-90 ms a frame. Here every statement block whose rectangle is away from the view gets
// `display: none` on its own parts (its path, its fields, the value blocks plugged into it).
// The blocks stay where they are in the workspace and in the DOM tree: only painting changes.
//
// A block's SVG group holds the group of the block below it, so a group cannot be hidden as a
// whole (everything after it would go too); its children are hidden instead, all but the groups
// of the statement blocks that hang on it.
import * as Blockly from 'blockly/core';

const OFF = 'ev3-off';

interface Item {
  els: Element[];
  left: number;
  top: number;
  right: number;
  bottom: number;
  off: boolean;
}

export interface Culler {
  /** The blocks changed (moved, added, removed, resized): measure again at the next frame. */
  refresh(): void;
  /** Counts for tests and for measuring. */
  stats(): { blocks: number; hidden: number };
  dispose(): void;
}

export function bindCulling(ws: Blockly.WorkspaceSvg): Culler {
  let items: Item[] = [];
  let hidden = new Set<Element>();
  let dirty = true;
  let frame = 0;
  let dragged: Blockly.BlockSvg | null = null;
  let gone = false;

  const measure = (): void => {
    dirty = false;
    items = [];
    const skip = new Set<Blockly.Block>();
    if (dragged) for (const b of dragged.getDescendants(false)) skip.add(b);
    for (const b of ws.getAllBlocks(false) as Blockly.BlockSvg[]) {
      // value blocks go with the block they are plugged into; a dragged stack is left alone
      if (b.outputConnection || skip.has(b) || b.isInsertionMarker() || !b.rendered) continue;
      const root = b.getSvgRoot();
      const below = new Set<Element>();
      for (const c of b.getChildren(false) as Blockly.BlockSvg[]) if (!c.outputConnection) below.add(c.getSvgRoot());
      const els: Element[] = [];
      for (const el of Array.from(root.children)) if (!below.has(el)) els.push(el);
      const p = b.getRelativeToSurfaceXY();
      items.push({ els, left: p.x, top: p.y, right: p.x + b.width, bottom: p.y + b.height, off: false });
    }
  };

  const apply = (): void => {
    if (gone) return;
    if (dirty) measure();
    const v = ws.getMetricsManager().getViewMetrics(true);
    // half a screen of blocks is kept around the view, so a fast pan does not show a gap
    const mx = Math.max(200, v.width * 0.5);
    const my = Math.max(200, v.height * 0.5);
    const l = v.left - mx;
    const r = v.left + v.width + mx;
    const t = v.top - my;
    const d = v.top + v.height + my;
    const now = new Set<Element>();
    for (const it of items) {
      it.off = it.right < l || it.left > r || it.bottom < t || it.top > d;
      if (it.off) for (const el of it.els) now.add(el);
    }
    for (const el of hidden) if (!now.has(el)) el.classList.remove(OFF);
    for (const el of now) if (!hidden.has(el)) el.classList.add(OFF);
    hidden = now;
  };

  const later = (): void => {
    if (frame || gone) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      // sizes and places are only right after Blockly has drawn what it had queued
      if (dirty) void Blockly.renderManagement.finishQueuedRenders().then(apply);
      else apply();
    });
  };

  // every pan and zoom step ends in translate(): the view is followed without waiting for an event
  const translate = ws.translate.bind(ws);
  ws.translate = (x: number, y: number): void => {
    translate(x, y);
    if (dirty) later();
    else apply();
  };

  const onEvent = (e: Blockly.Events.Abstract): void => {
    if (e.workspaceId !== ws.id) return;
    if (e.type === Blockly.Events.BLOCK_DRAG) {
      const ev = e as Blockly.Events.BlockDrag;
      dragged = ev.isStart && ev.blockId ? (ws.getBlockById(ev.blockId) as Blockly.BlockSvg | null) : null;
    } else if (e.type === Blockly.Events.VIEWPORT_CHANGE) {
      later();
      return;
    } else if (e.isUiEvent) {
      return;
    }
    dirty = true;
    later();
  };
  ws.addChangeListener(onEvent);
  later();

  return {
    refresh(): void {
      dirty = true;
      later();
    },
    stats: () => ({ blocks: items.length, hidden: items.filter((i) => i.off).length }),
    dispose(): void {
      gone = true;
      cancelAnimationFrame(frame);
      ws.removeChangeListener(onEvent);
      for (const el of hidden) el.classList.remove(OFF);
      hidden.clear();
    },
  };
}
