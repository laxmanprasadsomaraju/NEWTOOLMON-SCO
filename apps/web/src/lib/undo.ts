import { useCallback, useEffect, useState } from 'react'
import { back, begin, forth, step, type History } from './look'
/** Typing and sliding change a value many times over; pressing something changes it once. */
const flowing = () => !!document.activeElement?.matches('input, textarea, [contenteditable=true], [role=slider]')
/** A value whose changes can be taken back. What is typed or slid in one go counts as one change. */
export function useUndo<T>(start: T) {
  const [h, setH] = useState<History<T> & { at: number }>(() => ({ ...begin(start), at: 0 })), set = useCallback((v: T | ((old: T) => T)) => setH((o) => { const now = typeof v === 'function' ? (v as (x: T) => T)(o.now) : v, t = Date.now(); return t - o.at < 500 && o.past.length && flowing() ? { ...o, now, next: [], at: t } : { ...step(o, now), at: t } }), [])
  const undo = useCallback(() => setH((o) => ({ ...back(o), at: 0 })), []), redo = useCallback(() => setH((o) => ({ ...forth(o), at: 0 })), [])
  return { value: h.now, set, undo: h.past.length ? undo : undefined, redo: h.next.length ? redo : undefined }
}
export type Undo = Pick<ReturnType<typeof useUndo>, 'undo' | 'redo'>
/** Ctrl+Z and Ctrl+Shift+Z, except while typing, where the browser has its own. */
export function useUndoKeys({ undo, redo }: Undo, on = true) {
  useEffect(() => { if (!on) return; const f = (e: KeyboardEvent) => { if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== 'z' || (e.target as HTMLElement).closest('input,textarea,[contenteditable=true]')) return; const go = e.shiftKey ? redo : undo; if (go) { e.preventDefault(); go() } }; addEventListener('keydown', f); return () => removeEventListener('keydown', f) }, [undo, redo, on])
}
