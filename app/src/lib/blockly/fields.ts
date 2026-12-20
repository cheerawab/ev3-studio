// Custom Blockly fields of the EV3 catalog:
// - field_ev3_dropdown: a dropdown that keeps any value (e.g. a port number typed in text that is
//   not in the menu), so every program loads;
// - field_ev3_var: variable reference by NAME (no Blockly variable model); the menu lists the
//   declared variables of the right kind plus the parameters of the enclosing "define" block.
import * as Blockly from 'blockly/core';
import { parseParams } from './catalog';

export type VarKind = 'number' | 'text' | 'bool' | 'list' | 'image';

export const DECL_KINDS: Record<string, VarKind> = {
  ev3_decl_number: 'number',
  ev3_decl_text: 'text',
  ev3_decl_bool: 'bool',
  ev3_decl_list: 'list',
  ev3_decl_image: 'image',
};

type Option = [string, string];

/** Declared variables of a workspace in declaration order (variables stack first). */
export function declaredVariables(ws: Blockly.Workspace | null): { name: string; kind: VarKind }[] {
  if (!ws) return [];
  const out: { name: string; kind: VarKind }[] = [];
  const seen = new Set<string>();
  const add = (b: Blockly.Block) => {
    const kind = DECL_KINDS[b.type];
    const name = String(b.getFieldValue('NAME') ?? '').trim();
    if (kind && name && !seen.has(name)) {
      seen.add(name);
      out.push({ name, kind });
    }
  };
  for (const top of ws.getTopBlocks(false)) {
    if (top.type !== 'ev3_vars') continue;
    for (let b = top.getNextBlock(); b; b = b.getNextBlock()) add(b);
  }
  for (const t of Object.keys(DECL_KINDS)) ws.getBlocksByType(t, false).forEach(add);
  return out;
}

/** Parameters of the define block that contains `b`. */
export function enclosingParams(b: Blockly.Block | null): { name: string; kind: VarKind }[] {
  const root = b?.getRootBlock();
  if (!root || root.type !== 'ev3_def') return [];
  const ps = parseParams(String(root.getFieldValue('PARAMS') ?? '')) ?? [];
  return ps.map((p) => ({ name: p.name, kind: p.type }));
}

/** The workspace whose variables a block sees (the main workspace for flyout blocks). */
export function mainWorkspace(b: Blockly.Block | null): Blockly.Workspace | null {
  const ws = b?.workspace as Blockly.WorkspaceSvg | undefined;
  if (!ws) return null;
  return ws.isFlyout ? (ws.targetWorkspace ?? ws) : ws;
}

export class FieldEv3Dropdown extends Blockly.FieldDropdown {
  private base: Option[];

  constructor(options: Option[]) {
    super(function (this: Blockly.FieldDropdown) {
      return (this as FieldEv3Dropdown).menu();
    });
    this.base = options;
  }

  private menu(): Option[] {
    const opts = (this.base ?? []).slice();
    const v = this.getValue();
    if (v !== null && v !== undefined && v !== '' && !opts.some((o) => o[1] === v)) opts.push([String(v), String(v)]);
    return opts.length ? opts : [['?', '']];
  }

  override getOptions(): Blockly.MenuOption[] {
    return super.getOptions(false);
  }

  protected override doClassValidation_(v?: string): string | null {
    return typeof v === 'string' ? v : v === undefined ? null : String(v);
  }

  static override fromJson(o: Blockly.FieldDropdownFromJsonConfig): FieldEv3Dropdown {
    return new FieldEv3Dropdown((o.options ?? []) as Option[]);
  }
}

export class FieldEv3Var extends Blockly.FieldDropdown {
  readonly kinds: VarKind[];

  constructor(kinds: VarKind[]) {
    super(function (this: Blockly.FieldDropdown) {
      return (this as FieldEv3Var).menu();
    });
    this.kinds = kinds;
  }

  private menu(): Option[] {
    // While a whole program is being built, every field asks for its menu several times (for its
    // text and its screen-reader label) and each answer walks all declarations: a third of the
    // loading time of a large program. Nothing keeps these menus (getOptions() never caches),
    // and the field shows its value whatever the menu holds, so the value alone is enough here.
    if (bulk > 0) {
      const v = this.getValue();
      return v ? [[v, v]] : [['?', '']];
    }
    const b = this.getSourceBlock();
    const kinds = this.kinds ?? [];
    const names = [...enclosingParams(b), ...declaredVariables(mainWorkspace(b))]
      .filter((v) => kinds.includes(v.kind))
      .map((v) => v.name);
    const uniq = [...new Set(names)];
    const v = this.getValue();
    if (v && !uniq.includes(v)) uniq.push(v);
    return uniq.length ? uniq.map((n) => [n, n] as Option) : [['?', '']];
  }

  override getOptions(): Blockly.MenuOption[] {
    return super.getOptions(false);
  }

  protected override doClassValidation_(v?: string): string | null {
    return typeof v === 'string' ? v : v === undefined ? null : String(v);
  }

  static override fromJson(o: Blockly.FieldDropdownFromJsonConfig & { kinds?: VarKind[] }): FieldEv3Var {
    return new FieldEv3Var(o.kinds ?? ['number', 'text', 'bool']);
  }
}

/** What a click on a picture block does: opens the drawing pad (set by the app shell). */
export const pictureHook: { open: (name: string) => void } = { open: () => {} };

/**
 * The data of a picture of the drawing pad ("30x20:5,3,2") is long and unreadable: the block
 * shows its size, and a click opens the pad instead of a text box.
 */
export class FieldEv3Picture extends Blockly.FieldTextInput {
  constructor(value?: string) {
    super(value ?? '1x1:0');
  }

  protected override getDisplayText_(): string {
    const m = /^(\d+)x(\d+):/.exec(String(this.getValue() ?? ''));
    return m ? `${m[1]} × ${m[2]}` : '?';
  }

  protected override showEditor_(): void {
    const name = String(this.getSourceBlock()?.getFieldValue('NAME') ?? '');
    pictureHook.open(name);
  }

  static override fromJson(o: Blockly.FieldConfig & { text?: string }): FieldEv3Picture {
    return new FieldEv3Picture(o.text);
  }
}

let bulk = 0;
/**
 * Call before building many blocks at once; call the returned function when done (in `finally`).
 * In between, the variable menus hold only their own value.
 */
export function beginBulkLoad(): () => void {
  bulk++;
  let open = true;
  return () => {
    if (open) bulk--;
    open = false;
  };
}

/**
 * Blockly recomputes a field's screen-reader label on every value change, also before the field
 * has any element on the page; it finds that out by throwing an Error, thousands of times while a
 * program is built (each throw captures a stack). Answer "nothing to label yet" without the throw.
 */
function quietAriaBeforeInit(): void {
  type F = { recomputeAriaContext?: () => boolean; fieldGroup_?: unknown };
  const proto = Blockly.Field.prototype as unknown as F;
  const original = proto.recomputeAriaContext;
  if (typeof original !== 'function') return; // another Blockly version: leave it alone
  proto.recomputeAriaContext = function (this: F): boolean {
    return this.fieldGroup_ ? original.call(this) : false;
  };
}

let registered = false;
export function registerFields(): void {
  if (registered) return;
  registered = true;
  quietAriaBeforeInit();
  Blockly.fieldRegistry.register('field_ev3_dropdown', FieldEv3Dropdown);
  Blockly.fieldRegistry.register('field_ev3_var', FieldEv3Var);
  Blockly.fieldRegistry.register('field_ev3_picture', FieldEv3Picture);
}
