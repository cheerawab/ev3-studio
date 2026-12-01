// Undo/redo across block and text edits: one stack of program snapshots (text + block layout).
// Block edits commit immediately; typing is coalesced by the caller (commit after a pause).
import type { Layout } from './types';

export interface Snapshot {
  text: string;
  layout: Layout;
}

export class History {
  private undoStack: Snapshot[] = [];
  private redoStack: Snapshot[] = [];
  private current: Snapshot;

  constructor(
    initial: Snapshot,
    private limit = 200,
  ) {
    this.current = initial;
  }

  /** Starts over (new/opened file). */
  reset(s: Snapshot): void {
    this.undoStack = [];
    this.redoStack = [];
    this.current = s;
  }

  /** Records a new state; ignored when the text did not change. Returns true if recorded. */
  commit(s: Snapshot): boolean {
    if (s.text === this.current.text) {
      this.current = { ...this.current, layout: s.layout };
      return false;
    }
    this.undoStack.push(this.current);
    if (this.undoStack.length > this.limit) this.undoStack.shift();
    this.redoStack = [];
    this.current = s;
    return true;
  }

  undo(): Snapshot | null {
    const prev = this.undoStack.pop();
    if (!prev) return null;
    this.redoStack.push(this.current);
    this.current = prev;
    return prev;
  }

  redo(): Snapshot | null {
    const next = this.redoStack.pop();
    if (!next) return null;
    this.undoStack.push(this.current);
    this.current = next;
    return next;
  }

  get canUndo(): boolean {
    return this.undoStack.length > 0;
  }
  get canRedo(): boolean {
    return this.redoStack.length > 0;
  }
  get head(): Snapshot {
    return this.current;
  }
}
