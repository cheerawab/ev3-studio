// The block editor (contract: docs/STAGE_B_CONTRACTS.md "Block editor"): Blockly with the zelos
// renderer and the EV3 catalog from ev3-blocks. The app shell drives it (load/save/diagnostics);
// conversion to and from the IR happens in Rust (WASM).
import * as Blockly from 'blockly/core';
import * as ZhHant from 'blockly/msg/zh-hant';
import * as En from 'blockly/msg/en';
import type { BlocksDoc, Diag, Lang, Ports } from '../types';
import { t } from '../i18n';
import { askText, showMessage } from '../dialog';
import { localizedDefinitions, toolboxJson, parseParams, validName, type Catalog, type Json, type ToolboxBlock } from './catalog';
import { HAT_TYPES, registerCatalog, blocksTheme, setDefinitions, setUndoTarget, withPermissiveChecks, shadowFor, type CallParam } from './register';
import { beginBulkLoad, declaredVariables, DECL_KINDS, type VarKind } from './fields';
import { Patcher } from './patch';
import { RENDERER, registerRenderer } from './renderer';
import { bindCulling, type Culler } from './cull';
import { bindPinchZoom, zoomStep } from '../zoom';
import { screenEdit, registerScreenSetter, SCREEN_KINDS, SCREEN_INPUTS, type ScreenShape } from '../screenEdit.svelte';

export interface BlocksEditorOptions {
  catalog: unknown;
  lang: Lang;
  ports: Ports;
  /** After a user edit that may change the program (debounced); never after load(). */
  onChange(doc: BlocksDoc): void;
  onUndo(): void;
  onRedo(): void;
}

const LOCALES: Record<Lang, Record<string, string>> = {
  'zh-Hant': ZhHant as unknown as Record<string, string>,
  en: En as unknown as Record<string, string>,
};

/** Zoom range of the block workspace (zoom buttons, pinch, Ctrl/Cmd + wheel). */
export const BLOCKS_MIN_SCALE = 0.3;
export const BLOCKS_MAX_SCALE = 2;

const DECL_TYPE: Record<VarKind, string> = {
  number: 'ev3_decl_number',
  text: 'ev3_decl_text',
  bool: 'ev3_decl_bool',
  list: 'ev3_decl_list',
  image: 'ev3_decl_image',
};

type CallBlock = Blockly.BlockSvg & { ev3Call?: { name: string; params: CallParam[] }; loadExtraState(s: unknown): void };

export class BlocksEditor {
  readonly workspace: Blockly.WorkspaceSvg;
  private catalog: Catalog;
  private lang: Lang;
  private ports: Ports;
  private opts: BlocksEditorOptions;
  private meta: { name: string; trailing_comments: string[] } = { name: 'Program', trailing_comments: [] };
  private loading = false;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private warned = new Set<Blockly.BlockSvg>();
  private loadedOnce = false;
  /** Duration of the last load() in ms and whether it was incremental. */
  lastLoadMs = 0;
  lastLoadIncremental = false;
  /** Ids of the last loaded document -> ids of the blocks showing them (incremental loads keep
   * existing blocks). Cleared when the user edits (the shell then uses the workspace's own ids). */
  private alias = new Map<string, string>();
  /** Unrounded workspace scale during a pinch (Blockly rounds the scale to 3 decimals). */
  private pinchScale: number | null = null;
  private unbindPinch: () => void;
  /** Off-screen blocks are not painted (cull.ts). */
  readonly culler: Culler;

  constructor(el: HTMLElement, opts: BlocksEditorOptions) {
    this.opts = opts;
    this.catalog = opts.catalog as Catalog;
    this.lang = opts.lang;
    this.ports = opts.ports;
    Blockly.setLocale(LOCALES[this.lang]);
    setDefinitions(localizedDefinitions(this.catalog, this.lang));
    registerCatalog(this.catalog);
    registerRenderer();
    const theme = blocksTheme(document.documentElement.dataset.theme === 'dark');
    Blockly.dialog.setPrompt((msg, def, cb) => {
      void askText(msg, def).then(cb);
    });
    this.workspace = Blockly.inject(el, {
      renderer: RENDERER,
      theme,
      toolbox: toolboxJson(this.catalog, this.lang, this.ports) as unknown as Blockly.utils.toolbox.ToolboxDefinition,
      media: './blockly-media/',
      sounds: true,
      trashcan: true,
      collapse: true,
      // "Disable block" is off: the text form of a program has no place for a block that is there
      // but does not run, so the block would still run and be enabled again after any change
      disable: false,
      grid: { spacing: 24, length: 2, colour: '#dde3ec', snap: false },
      // wheel: false = Blockly's own wheel handler only scrolls (two-finger slide / mouse wheel,
      // both axes, Shift = sideways); pinch and Ctrl/Cmd + wheel are handled by bindPinchZoom below.
      // pinch: true = two-finger pinch on a touch screen (pointer events).
      zoom: { controls: true, wheel: false, startScale: 0.72, maxScale: BLOCKS_MAX_SCALE, minScale: BLOCKS_MIN_SCALE, scaleSpeed: 1.15, pinch: true },
      move: { scrollbars: true, drag: true, wheel: true },
      plugins: { connectionChecker: 'ev3_checker', flyoutsVerticalToolbox: 'ev3_flyout' },
    });
    this.workspace.MAX_UNDO = 0;
    this.workspace.registerToolboxCategoryCallback('EV3_VARIABLES', () => this.variablesFlyout() as unknown as Blockly.utils.toolbox.FlyoutDefinition);
    this.workspace.registerToolboxCategoryCallback('EV3_MYBLOCKS', () => this.myBlocksFlyout() as unknown as Blockly.utils.toolbox.FlyoutDefinition);
    for (const k of ['number', 'text', 'bool', 'list'] as VarKind[]) {
      this.workspace.registerButtonCallback(`EV3_NEW_${k.toUpperCase()}`, () => void this.newVariable(k));
    }
    this.workspace.registerButtonCallback('EV3_NEW_BLOCK', () => void this.newMyBlock());
    this.workspace.addChangeListener((e) => this.onEvent(e));
    this.culler = bindCulling(this.workspace);
    setUndoTarget({ onUndo: () => this.opts.onUndo(), onRedo: () => this.opts.onRedo() });
    registerScreenSetter((id, vals, phase) => this.setScreenValues(id, vals, phase));
    this.unbindPinch = bindPinchZoom(el, {
      zoom: (f, x, y) => this.zoomBy(f, x, y),
      // pinching over the toolbox or the flyout does nothing (the page does not zoom either)
      accept: (t) => !(t instanceof Element && t.closest('.blocklyToolbox, .blocklyFlyout')),
    });
  }

  // ---- editing Display blocks on the simulated LCD (ScreenOverlay) -------------------------------

  private screenDragging = false;

  /** The selected Display block (or the Display block around a selected number) as a ScreenShape. */
  private refreshScreenShape(): void {
    const sel = Blockly.getSelected() as unknown;
    let b = sel && typeof (sel as Blockly.BlockSvg).getInputTargetBlock === 'function' ? (sel as Blockly.BlockSvg) : null;
    if (b && !SCREEN_KINDS[b.type] && b.getParent() && SCREEN_KINDS[b.getParent()!.type]) b = b.getParent() as Blockly.BlockSvg;
    if (!b || !SCREEN_KINDS[b.type] || b.isDisposed() || b.workspace !== this.workspace) {
      if (screenEdit.shape) screenEdit.shape = null;
      return;
    }
    const kind = SCREEN_KINDS[b.type];
    const v: Record<string, number | null> = {};
    for (const name of SCREEN_INPUTS[kind]) {
      const t = b.getInputTargetBlock(name);
      const n = t && t.type === 'ev3_number' ? Number(t.getFieldValue('NUM')) : NaN;
      v[name] = Number.isFinite(n) ? n : null;
    }
    let text = '';
    if (kind === 'text') {
      const t = b.getInputTargetBlock('VALUE');
      if (t?.type === 'ev3_text') text = String(t.getFieldValue('TEXT') ?? '');
      else if (t?.type === 'ev3_number') text = String(t.getFieldValue('NUM') ?? '');
      else text = '?????';
    }
    const shape: ScreenShape = {
      blockId: b.id,
      kind,
      v,
      text,
      font: Number(b.getFieldValue('FONT') ?? 0) || 0,
      fill: b.getFieldValue('FILL') === 'FILL',
      white: b.getFieldValue('COLOR') === 'WHITE',
    };
    if (this.screenDragging && screenEdit.shape?.blockId === shape.blockId) return; // the overlay owns the values while dragging
    screenEdit.shape = shape;
  }

  private setScreenValues(blockId: string, values: Record<string, number>, phase: 'start' | 'move' | 'end'): void {
    const b = this.workspace.getBlockById(blockId);
    if (!b) return;
    if (phase === 'start') {
      this.screenDragging = true;
      Blockly.Events.setGroup(true);
    }
    for (const [name, val] of Object.entries(values)) {
      const t = b.getInputTargetBlock(name);
      if (t?.type === 'ev3_number' && Number(t.getFieldValue('NUM')) !== val) t.setFieldValue(val, 'NUM');
    }
    if (phase === 'end') {
      Blockly.Events.setGroup(false);
      this.screenDragging = false;
      this.refreshScreenShape();
      clearTimeout(this.timer);
      this.timer = setTimeout(() => this.emit(), 50);
    }
  }

  /** Switches the block workspace between the light and the dark theme. */
  setDark(dark: boolean): void {
    this.workspace.setTheme(blocksTheme(dark));
  }

  // ---- contract ----------------------------------------------------------------------------------

  /**
   * Shows `doc`. With `incremental`, only the blocks that differ are replaced (much faster for a
   * small text edit in a large program); otherwise the workspace is rebuilt.
   */
  load(doc: BlocksDoc, incremental = false): void {
    const t0 = performance.now();
    const ws = this.workspace;
    const keepView = this.loadedOnce;
    const sx = ws.scrollX;
    const sy = ws.scrollY;
    this.meta = { name: doc.name, trailing_comments: [...(doc.trailing_comments ?? [])] };
    this.loading = true;
    clearTimeout(this.timer);
    this.warned.clear();
    this.alias.clear();
    let done = false;
    Blockly.Events.disable();
    const endBulk = beginBulkLoad();
    try {
      ws.setResizesEnabled(false);
      if (incremental && this.loadedOnce && ws.getTopBlocks(false).length) {
        try {
          const before = Blockly.serialization.workspaces.save(ws) as { blocks?: { blocks?: Blockly.serialization.blocks.State[] } };
          const after = (doc.workspace ?? {}) as { blocks?: { blocks?: Blockly.serialization.blocks.State[] } };
          const p = new Patcher(ws);
          withPermissiveChecks(() => p.patchWorkspace(before.blocks?.blocks ?? [], after.blocks?.blocks ?? []));
          this.alias = p.alias;
          done = true;
        } catch (e) {
          console.warn('incremental block update failed, rebuilding', e);
          this.alias.clear();
        }
      }
      if (!done) {
        ws.clear();
        withPermissiveChecks(() =>
          Blockly.serialization.workspaces.load((doc.workspace ?? {}) as Parameters<typeof Blockly.serialization.workspaces.load>[0], ws, { recordUndo: false }),
        );
      }
    } finally {
      endBulk();
      ws.setResizesEnabled(true);
      Blockly.Events.enable();
      this.loading = false;
    }
    this.syncFolds();
    // Blockly turns the tracking of every new stack's connections on 1 ms after making it
    // (serialization/blocks.ts appendInternal): fold again after that
    setTimeout(() => this.syncFolds(), 20);
    // events were off: the culler did not see the blocks change
    this.culler.refresh();
    if (keepView) ws.scroll(sx, sy);
    else this.resetView();
    this.loadedOnce = true;
    this.lastLoadIncremental = done;
    this.lastLoadMs = performance.now() - t0;
  }

  /**
   * A collapsed head of a stack hides the stack. Blockly's own collapsing only shrinks the one
   * block (it folds what is plugged INTO a block, and here the body hangs BELOW the head), so the
   * blocks below are hidden with a CSS class on the head's group, and their connections leave
   * the drop-target list: nothing can be snapped to a block that is not shown.
   */
  private syncFolds(): void {
    for (const top of this.workspace.getTopBlocks(false) as Blockly.BlockSvg[]) {
      const root = top.getSvgRoot();
      const fold = HAT_TYPES.has(top.type) && top.isCollapsed();
      if (!fold && !root.classList.contains('ev3-folded')) continue;
      root.classList.toggle('ev3-folded', fold);
      (top.nextConnection as Blockly.RenderedConnection | null)?.setTracking(!fold);
      (top.getNextBlock() as Blockly.BlockSvg | null)?.setConnectionTracking(!fold);
    }
  }

  private resolve(id: string): Blockly.BlockSvg | null {
    let b = this.workspace.getBlockById(this.alias.get(id) ?? id) as Blockly.BlockSvg | null;
    while (b && b.isShadow()) b = b.getParent() as Blockly.BlockSvg | null;
    return b;
  }

  save(): BlocksDoc {
    return {
      name: this.meta.name,
      trailing_comments: [...this.meta.trailing_comments],
      workspace: Blockly.serialization.workspaces.save(this.workspace),
    };
  }

  setDiagnostics(diags: Diag[]): void {
    const byBlock = new Map<Blockly.BlockSvg, string[]>();
    for (const d of diags) {
      if (!d.blockId) continue;
      const b = this.resolve(d.blockId);
      if (!b) continue;
      const list = byBlock.get(b) ?? [];
      list.push(t(d.severity === 'error' ? 'diag.item_error' : 'diag.item_warning', { msg: d.message }));
      byBlock.set(b, list);
    }
    Blockly.Events.disable();
    try {
      for (const b of this.warned) {
        if (b.isDisposed() || byBlock.has(b)) continue;
        b.setWarningText(null, 'ev3');
        b.removeClass('ev3-error');
      }
      this.warned.clear();
      for (const [b, msgs] of byBlock) {
        b.setWarningText(msgs.join('\n'), 'ev3');
        b.addClass('ev3-error');
        this.warned.add(b);
      }
    } finally {
      Blockly.Events.enable();
    }
    this.culler.refresh();
  }

  setLang(lang: Lang): void {
    if (lang === this.lang) return;
    this.lang = lang;
    Blockly.setLocale(LOCALES[lang]);
    setDefinitions(localizedDefinitions(this.catalog, lang));
    this.workspace.updateToolbox(toolboxJson(this.catalog, lang, this.ports) as unknown as Blockly.utils.toolbox.ToolboxDefinition);
    // re-create the blocks so their labels use the new language
    this.load(this.save());
  }

  setPorts(ports: Ports): void {
    this.ports = { motors: [...ports.motors], sensors: [...ports.sensors] } as Ports;
    this.workspace.updateToolbox(toolboxJson(this.catalog, this.lang, this.ports) as unknown as Blockly.utils.toolbox.ToolboxDefinition);
  }

  /**
   * Ids of the blocks whose own words (labels, menu choices, numbers, names; not the blocks
   * plugged into them) contain `query`, in reading order of the stacks. Case does not matter.
   */
  find(query: string): string[] {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    const out = new Set<string>();
    for (const b of this.workspace.getAllBlocks(true)) {
      if (b.isInsertionMarker()) continue;
      const words = b.inputList.flatMap((i) => i.fieldRow.map((f) => f.getText())).join(' ');
      if (!words.toLowerCase().includes(q)) continue;
      // a number or text typed into a block counts for that block
      let t: Blockly.Block | null = b;
      while (t && t.isShadow()) t = t.getParent();
      if (t) out.add(t.id);
    }
    return [...out];
  }

  select(blockId: string): void {
    const b = this.resolve(blockId);
    if (!b) return;
    // inside a collapsed stack nothing can be seen: open it
    const root = b.getRootBlock();
    if (root.isCollapsed()) {
      root.setCollapsed(false);
      this.syncFolds();
    }
    this.workspace.centerOnBlock(b.id);
    try {
      Blockly.common.setSelected(b);
    } catch {
      /* selection API differs between versions */
    }
  }

  resize(): void {
    Blockly.svgResize(this.workspace);
  }

  /** Zooms by `factor` around a client point (pinch, Ctrl/Cmd + wheel), within the zoom range. */
  zoomBy(factor: number, clientX: number, clientY: number): void {
    const ws = this.workspace;
    if (ws.isDragging()) return;
    const z = ws.options.zoomOptions;
    const step = zoomStep(this.pinchScale, ws.scale, factor, z.minScale, z.maxScale, 1000);
    this.pinchScale = step.exact;
    if (step.shown === ws.scale) return;
    const p = Blockly.browserEvents.mouseToSvg({ clientX, clientY } as MouseEvent, ws.getParentSvg(), ws.getInverseScreenCTM());
    // Blockly's zoom keeps the point under (x, y) fixed; newScale = scale * scaleSpeed^amount
    ws.zoom(p.x, p.y, Math.log(step.shown / ws.scale) / Math.log(z.scaleSpeed));
  }

  /** Scrolls so the top-left of the program is visible. */
  resetView(): void {
    const ws = this.workspace;
    Blockly.svgResize(ws);
    const tops = ws.getTopBlocks(true);
    if (!tops.length) {
      ws.scrollCenter();
      return;
    }
    let minX = Infinity;
    let minY = Infinity;
    for (const b of tops) {
      const xy = b.getRelativeToSurfaceXY();
      minX = Math.min(minX, xy.x);
      minY = Math.min(minY, xy.y);
    }
    const s = ws.scale;
    ws.scroll(-minX * s + 24, -minY * s + 24);
  }

  dispose(): void {
    clearTimeout(this.timer);
    this.unbindPinch();
    this.culler.dispose();
    registerScreenSetter(null);
    screenEdit.shape = null;
    setUndoTarget(null);
    this.workspace.dispose();
  }

  // ---- events -------------------------------------------------------------------------------------

  private onEvent(e: Blockly.Events.Abstract): void {
    if (e.workspaceId === this.workspace.id && (e.type === Blockly.Events.SELECTED || !e.isUiEvent)) this.refreshScreenShape();
    if (this.loading || e.isUiEvent || e.workspaceId !== this.workspace.id) return;
    if (e.type === Blockly.Events.FINISHED_LOADING) return;
    if (e.type === Blockly.Events.BLOCK_CHANGE) this.syncNames(e as Blockly.Events.BlockChange);
    // also after a move: dropping a stack makes Blockly track all its connections again
    this.syncFolds();
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.emit(), 100);
  }

  private emit(): void {
    if (this.loading) return;
    if (this.workspace.isDragging() || this.screenDragging) {
      this.timer = setTimeout(() => this.emit(), 100);
      return;
    }
    // from now on the shell refers to blocks by their workspace ids (blocks_to_text id map)
    this.alias.clear();
    this.opts.onChange(this.save());
  }

  /** Renaming a variable or a block (or changing parameters) updates the blocks that use it. */
  private syncNames(e: Blockly.Events.BlockChange): void {
    if (e.element !== 'field' || !e.blockId) return;
    const b = this.workspace.getBlockById(e.blockId);
    if (!b) return;
    const oldV = String(e.oldValue ?? '');
    const newV = String(e.newValue ?? '');
    if (DECL_KINDS[b.type] && e.name === 'NAME' && oldV && newV && oldV !== newV) {
      for (const x of this.workspace.getAllBlocks(false)) {
        for (const input of x.inputList) {
          for (const f of input.fieldRow) {
            if (f.name === 'VAR' && f.getValue() === oldV) f.setValue(newV);
          }
        }
      }
    }
    if (b.type === 'ev3_def' && (e.name === 'NAME' || e.name === 'PARAMS')) {
      const name = String(b.getFieldValue('NAME') ?? '');
      const match = e.name === 'NAME' ? oldV : name;
      const params = (parseParams(String(b.getFieldValue('PARAMS') ?? '')) ?? null) as CallParam[] | null;
      for (const c of this.workspace.getBlocksByType('ev3_call', false) as CallBlock[]) {
        if (c.ev3Call?.name !== match) continue;
        c.loadExtraState({ name, params: params ?? c.ev3Call.params });
      }
    }
  }

  // ---- flyouts ------------------------------------------------------------------------------------

  private template(type: string, fields?: Record<string, unknown>, extra?: Partial<ToolboxBlock>): Json {
    const tpl = this.catalog.templates[type] ?? { kind: 'block', type };
    return { ...tpl, ...(extra ?? {}), fields: { ...(tpl.fields ?? {}), ...(fields ?? {}) } };
  }

  private variablesFlyout(): Json[] {
    // (pictures of the drawing pad are not variables: they have their own block)
    const vars = declaredVariables(this.workspace).filter((v) => v.kind !== 'image');
    const out: Json[] = [
      { kind: 'button', text: t('blocks.new_number'), callbackKey: 'EV3_NEW_NUMBER' },
      { kind: 'button', text: t('blocks.new_text'), callbackKey: 'EV3_NEW_TEXT' },
      { kind: 'button', text: t('blocks.new_bool'), callbackKey: 'EV3_NEW_BOOL' },
      { kind: 'button', text: t('blocks.new_list'), callbackKey: 'EV3_NEW_LIST' },
    ];
    const scalars = vars.filter((v) => v.kind !== 'list');
    const numbers = vars.filter((v) => v.kind === 'number');
    const lists = vars.filter((v) => v.kind === 'list');
    if (!vars.length) {
      out.push({ kind: 'label', text: t('blocks.no_variables') });
      return out;
    }
    out.push({ kind: 'sep', gap: '24' });
    for (const v of scalars) out.push(this.template('ev3_var', { VAR: v.name }));
    if (scalars.length) {
      out.push({ kind: 'sep', gap: '24' });
      out.push(this.template('ev3_set', { VAR: scalars[0].name }));
    }
    if (numbers.length) out.push(this.template('ev3_change', { VAR: numbers[0].name }));
    if (lists.length) {
      out.push({ kind: 'sep', gap: '24' });
      const l = lists[0].name;
      for (const ty of ['ev3_list_item', 'ev3_list_length', 'ev3_list_set', 'ev3_list_append']) out.push(this.template(ty, { VAR: l }));
    }
    return out;
  }

  private myBlocksFlyout(): Json[] {
    const out: Json[] = [{ kind: 'button', text: t('blocks.new_block'), callbackKey: 'EV3_NEW_BLOCK' }];
    const defs = this.workspace.getBlocksByType('ev3_def', false);
    if (!defs.length) {
      out.push({ kind: 'label', text: t('blocks.no_myblocks') });
      return out;
    }
    for (const d of defs) {
      const name = String(d.getFieldValue('NAME') ?? '');
      const params = (parseParams(String(d.getFieldValue('PARAMS') ?? '')) ?? []) as CallParam[];
      const inputs: Record<string, unknown> = {};
      params.forEach((p, i) => {
        const sh = shadowFor(p.type);
        if (sh) inputs[`ARG${i}`] = { shadow: sh };
      });
      out.push({ kind: 'block', type: 'ev3_call', extraState: { name, params }, inputs });
    }
    return out;
  }

  private async newVariable(kind: VarKind): Promise<void> {
    const name = (await askText(t(`blocks.ask_${kind}`), ''))?.trim();
    if (!name) return;
    if (!validName(name)) {
      await showMessage(t('blocks.bad_name', { name }));
      return;
    }
    if (declaredVariables(this.workspace).some((v) => v.name === name)) {
      await showMessage(t('blocks.dup_var', { name }));
      return;
    }
    const ws = this.workspace;
    let hat = ws.getTopBlocks(false).find((b) => b.type === 'ev3_vars') as Blockly.BlockSvg | undefined;
    Blockly.Events.setGroup(true);
    try {
      if (!hat) {
        hat = Blockly.serialization.blocks.append({ type: 'ev3_vars', x: 20, y: 20 }, ws) as Blockly.BlockSvg;
      }
      let last: Blockly.Block = hat;
      while (last.getNextBlock()) last = last.getNextBlock()!;
      const decl = Blockly.serialization.blocks.append({ type: DECL_TYPE[kind], fields: { NAME: name } }, ws) as Blockly.BlockSvg;
      if (last.nextConnection && decl.previousConnection) last.nextConnection.connect(decl.previousConnection);
    } finally {
      Blockly.Events.setGroup(false);
    }
    ws.refreshToolboxSelection();
  }

  private async newMyBlock(): Promise<void> {
    const name = (await askText(t('blocks.ask_block'), ''))?.trim();
    if (!name) return;
    // say why nothing is made (a name with a space, a symbol or a leading digit; a name in use)
    if (!validName(name)) {
      await showMessage(t('blocks.bad_name', { name }));
      return;
    }
    if (this.workspace.getBlocksByType('ev3_def', false).some((d) => d.getFieldValue('NAME') === name)) {
      await showMessage(t('blocks.dup_block', { name }));
      return;
    }
    const ws = this.workspace;
    const box = ws.getBlocksBoundingBox();
    const x = Number.isFinite(box.right) ? box.right + 60 : 40;
    const y = Number.isFinite(box.top) ? box.top : 40;
    const b = Blockly.serialization.blocks.append({ type: 'ev3_def', x, y, fields: { NAME: name, PARAMS: '' } }, ws) as Blockly.BlockSvg;
    ws.centerOnBlock(b.id);
    ws.refreshToolboxSelection();
  }
}
