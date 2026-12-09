// Registers the EV3 catalog with Blockly: block definitions (localised at creation time),
// mutators of the call / unsupported blocks, custom fields, the theme, a connection checker that
// can be made permissive while loading, and undo/redo shortcuts routed to the app's history.
import * as Blockly from 'blockly/core';
import type { Catalog, Json } from './catalog';
import { registerFields } from './fields';
import { t } from '../i18n';

/** Localised definitions used by `init()` of every block type (swapped on language change). */
let defs = new Map<string, Json>();

export function setDefinitions(d: Map<string, Json>): void {
  defs = d;
}

// ---- connection checker -------------------------------------------------------------------------

let permissive = false;

/** While loading a program that came from text, type checks are off so every program loads (the
 * IR checker reports the type error and the block gets a red badge). */
export function withPermissiveChecks<T>(f: () => T): T {
  const old = permissive;
  permissive = true;
  try {
    return f();
  } finally {
    permissive = old;
  }
}

class Ev3ConnectionChecker extends Blockly.ConnectionChecker {
  override doTypeChecks(a: Blockly.Connection, b: Blockly.Connection): boolean {
    return permissive || super.doTypeChecks(a, b);
  }
}

// ---- mutators -----------------------------------------------------------------------------------

export interface CallParam {
  name: string;
  type: 'number' | 'text' | 'bool';
}

interface CallState {
  name: string;
  params: CallParam[];
}

type CallBlock = Blockly.BlockSvg & { ev3Call?: CallState; updateShape_(): void };

export function shadowFor(type: CallParam['type']): Json | null {
  if (type === 'text') return { type: 'ev3_text', fields: { TEXT: '' } };
  if (type === 'bool') return null;
  return { type: 'ev3_number', fields: { NUM: 0 } };
}

const callMutator = {
  saveExtraState(this: CallBlock): CallState {
    return { name: this.ev3Call?.name ?? '', params: (this.ev3Call?.params ?? []).map((p) => ({ ...p })) };
  },
  loadExtraState(this: CallBlock, state: CallState): void {
    this.ev3Call = { name: state?.name ?? '', params: Array.isArray(state?.params) ? state.params : [] };
    this.updateShape_();
  },
  updateShape_(this: CallBlock): void {
    const st = this.ev3Call ?? { name: '', params: [] };
    this.setFieldValue(st.name, 'NAME');
    let i = 0;
    for (; i < st.params.length; i++) {
      const p = st.params[i];
      const name = `ARG${i}`;
      let input = this.getInput(name);
      const fresh = !input;
      if (!input) input = this.appendValueInput(name);
      input.setCheck(p.type === 'bool' ? 'Boolean' : null);
      const label = `ARGL${i}`;
      if (this.getField(label)) this.setFieldValue(`${p.name}:`, label);
      else input.appendField(new Blockly.FieldLabel(`${p.name}:`), label);
      if (fresh && !this.isInFlyout && this.workspace && !this.workspace.isFlyout) {
        const sh = shadowFor(p.type);
        if (sh && input.connection && !input.connection.targetBlock()) input.connection.setShadowState(sh as unknown as Blockly.serialization.blocks.State);
      }
    }
    while (this.getInput(`ARG${i}`)) {
      this.removeInput(`ARG${i}`);
      i++;
    }
  },
};

type UnsupportedBlock = Blockly.Block & { ev3Unsupported?: { target: string; xml: string } };

/**
 * Lucide "triangle-alert" (ISC licence, https://lucide.dev), white outline, shown in front of the
 * label of an imported EV3-G block that cannot run. Blockly fields cannot host Svelte components,
 * so the icon is an SVG data URI built from Lucide's path data.
 */
export const WARNING_ICON_URI =
  'data:image/svg+xml,' +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" ' +
      'stroke-width="2" stroke-linecap="round" stroke-linejoin="round">' +
      '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/>' +
      '<path d="M12 9v4"/><path d="M12 17h.01"/></svg>',
  );

/** Runs when an unsupported block is created (after its label fields exist). */
function unsupportedInit(this: Blockly.Block): void {
  this.inputList[0]?.insertFieldAt(0, new Blockly.FieldImage(WARNING_ICON_URI, 16, 16, t('diag.sev_warning')));
}

const unsupportedMutator = {
  saveExtraState(this: UnsupportedBlock) {
    return { ...(this.ev3Unsupported ?? { target: '', xml: '' }) };
  },
  loadExtraState(this: UnsupportedBlock, s: { target?: string; xml?: string }) {
    this.ev3Unsupported = { target: s?.target ?? '', xml: s?.xml ?? '' };
    this.setFieldValue(this.ev3Unsupported.target.replace(/\.vix$/i, ''), 'TARGET');
  },
};

// ---- undo / redo ----------------------------------------------------------------------------------

export interface UndoTarget {
  onUndo(): void;
  onRedo(): void;
}

/** The editor that receives undo/redo from Blockly shortcuts and the context menu. */
let undoTarget: UndoTarget | null = null;
export function setUndoTarget(t: UndoTarget | null): void {
  undoTarget = t;
}

/** The blocks that head a stack: only these can be collapsed (the layout keeps it per stack). */
export const HAT_TYPES = new Set(['ev3_main', 'ev3_thread', 'ev3_def', 'ev3_vars']);

/**
 * "Collapse" in the block menu only for the head of a stack. Blockly offers it on every block,
 * but which inner blocks are collapsed cannot be kept in the program file, so it would be lost
 * with the next change of the text.
 */
function registerCollapse(): void {
  const menu = Blockly.ContextMenuRegistry.registry;
  const id = 'blockCollapseExpand';
  if (menu.getItem(id)) menu.unregister(id);
  const hat = (scope: { block?: Blockly.BlockSvg }) => {
    const b = scope.block;
    return b && HAT_TYPES.has(b.type) && !b.isInFlyout ? b : null;
  };
  menu.register({
    id,
    scopeType: Blockly.ContextMenuRegistry.ScopeType.BLOCK,
    weight: 4,
    displayText: (scope) => (hat(scope)?.isCollapsed() ? Blockly.Msg['EXPAND_BLOCK'] : Blockly.Msg['COLLAPSE_BLOCK']) ?? '',
    preconditionFn: (scope) => (hat(scope) ? 'enabled' : 'hidden'),
    callback: (scope) => {
      const b = hat(scope);
      b?.setCollapsed(!b.isCollapsed());
    },
  });
}

function registerUndo(): void {
  const reg = Blockly.ShortcutRegistry.registry;
  const K = Blockly.utils.KeyCodes;
  // modifier key codes (Blockly's own `modifierKeys` enum values are these key codes)
  const M = { Control: K.CTRL, Meta: K.META, Shift: K.SHIFT };
  for (const n of ['undo', 'redo']) {
    try {
      reg.unregister(n);
    } catch {
      /* not registered */
    }
  }
  reg.register({
    name: 'undo',
    preconditionFn: (ws) => !ws.isReadOnly(),
    callback: (_ws, e) => {
      e.preventDefault();
      undoTarget?.onUndo();
      return true;
    },
    keyCodes: [reg.createSerializedKey(K.Z, [M.Control]), reg.createSerializedKey(K.Z, [M.Meta])],
  });
  reg.register({
    name: 'redo',
    preconditionFn: (ws) => !ws.isReadOnly(),
    callback: (_ws, e) => {
      e.preventDefault();
      undoTarget?.onRedo();
      return true;
    },
    keyCodes: [
      reg.createSerializedKey(K.Z, [M.Control, M.Shift]),
      reg.createSerializedKey(K.Z, [M.Meta, M.Shift]),
      reg.createSerializedKey(K.Y, [M.Control]),
    ],
  });
  const menu = Blockly.ContextMenuRegistry.registry;
  for (const [id, label, fn, weight] of [
    ['undoWorkspace', 'UNDO', () => undoTarget?.onUndo(), 1],
    ['redoWorkspace', 'REDO', () => undoTarget?.onRedo(), 2],
  ] as const) {
    if (menu.getItem(id)) menu.unregister(id);
    menu.register({
      id,
      displayText: () => Blockly.Msg[label] ?? label,
      preconditionFn: () => 'enabled',
      callback: () => fn(),
      scopeType: Blockly.ContextMenuRegistry.ScopeType.WORKSPACE,
      weight,
    });
  }
}

// ---- registration ---------------------------------------------------------------------------------

let done = false;
let theme: Blockly.Theme | null = null;
let darkTheme: Blockly.Theme | null = null;

/** Scale of the blocks in the toolbox flyout: fixed, so zooming the workspace does not zoom the palette. */
export const FLYOUT_SCALE = 0.72;

/** Vertical toolbox flyout whose blocks keep their size when the workspace is zoomed. */
class Ev3Flyout extends Blockly.VerticalFlyout {
  override getFlyoutScale(): number {
    return FLYOUT_SCALE;
  }
}

/** Registers fields, mutators, checker, shortcuts and every block type of the catalog (once). */
export function registerCatalog(c: Catalog): Blockly.Theme {
  if (!done) {
    done = true;
    registerFields();
    Blockly.Extensions.registerMutator('ev3_call_mutator', callMutator);
    Blockly.Extensions.registerMutator('ev3_unsupported_mutator', unsupportedMutator, unsupportedInit);
    Blockly.registry.register(Blockly.registry.Type.CONNECTION_CHECKER, 'ev3_checker', Ev3ConnectionChecker, true);
    Blockly.registry.register(Blockly.registry.Type.FLYOUTS_VERTICAL_TOOLBOX, 'ev3_flyout', Ev3Flyout, true);
    registerUndo();
    registerCollapse();
  }
  for (const d of c.blocks) {
    const type = d.type as string;
    Blockly.Blocks[type] = {
      init(this: Blockly.Block) {
        const def = defs.get(type) ?? d;
        this.jsonInit(def);
      },
    };
  }
  if (!theme) {
    theme = Blockly.Theme.defineTheme('ev3studio', {
      name: 'ev3studio',
      base: Blockly.Themes.Classic,
      blockStyles: c.styles as unknown as { [k: string]: Blockly.Theme.BlockStyle },
      categoryStyles: Object.fromEntries(c.categories.map((cat) => [cat.id, { colour: cat.colour }])),
      componentStyles: {
        workspaceBackgroundColour: '#f7f9fc',
        toolboxBackgroundColour: '#ffffff',
        toolboxForegroundColour: '#1f2933',
        flyoutBackgroundColour: '#eaeef4',
        flyoutForegroundColour: '#1f2933',
        flyoutOpacity: 0.96,
        scrollbarColour: '#bcc5d3',
        scrollbarOpacity: 0.8,
        insertionMarkerColour: '#000000',
        insertionMarkerOpacity: 0.2,
        cursorColour: '#ff9f1a',
      },
      fontStyle: { family: "system-ui, -apple-system, 'PingFang TC', 'Microsoft JhengHei', 'Noto Sans TC', sans-serif", weight: '600', size: 12 },
      startHats: false,
    });
    darkTheme = Blockly.Theme.defineTheme('ev3studio-dark', {
      name: 'ev3studio-dark',
      base: theme,
      componentStyles: {
        workspaceBackgroundColour: '#171c23',
        toolboxBackgroundColour: '#1d232b',
        toolboxForegroundColour: '#e4e9f0',
        flyoutBackgroundColour: '#242b35',
        flyoutForegroundColour: '#e4e9f0',
        flyoutOpacity: 0.97,
        scrollbarColour: '#4a5565',
        scrollbarOpacity: 0.8,
        insertionMarkerColour: '#ffffff',
        insertionMarkerOpacity: 0.3,
        cursorColour: '#ffad33',
      },
    });
  }
  return theme;
}

/** The block theme for the light or dark app theme (registerCatalog must have run). */
export function blocksTheme(dark: boolean): Blockly.Theme {
  return (dark ? darkTheme : theme) as Blockly.Theme;
}
