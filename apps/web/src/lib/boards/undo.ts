export type Change = { label: string; undo: () => Promise<unknown> | unknown; redo?: () => Promise<unknown> | unknown }
/** Bounded history. A step that fails is dropped: the state it wanted to restore is gone. */
export class UndoStack {
  private past: Change[] = []; private future: Change[] = []; private busy = false
  constructor(private max = 50) {}
  push(c: Change) { this.past.push(c); if (this.past.length > this.max) this.past.shift(); this.future = [] }
  get canUndo() { return this.past.length > 0 }
  get canRedo() { return this.future.length > 0 }
  private async step(from: Change[], to: Change[], run: (c: Change) => unknown) {
    if (this.busy) return null
    const c = from.pop(); if (!c) return null
    this.busy = true
    try { await run(c); if (c.redo) to.push(c); return c.label } finally { this.busy = false }
  }
  undo() { return this.step(this.past, this.future, (c) => c.undo()) }
  redo() { return this.step(this.future, this.past, (c) => c.redo?.()) }
}
