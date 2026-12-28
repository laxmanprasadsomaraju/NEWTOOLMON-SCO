/** Dashboard layout: a 12-column grid where every tile falls upward until it rests on another. */
export const COLS = 12
export type Box = { id: string; x: number; y: number; w: number; h: number }
const mid = (b: Box) => b.y + b.h / 2
const clamp = (b: Box, min = 1): Box => { const w = Math.max(min, Math.min(COLS, b.w)); return { ...b, w, h: Math.max(1, b.h), x: Math.max(0, Math.min(COLS - w, b.x)), y: Math.max(0, b.y) } }
function settle(ordered: Box[]): Box[] {
  const done: Box[] = []
  for (const b of ordered) done.push({ ...b, y: Math.max(0, ...done.filter((d) => d.x < b.x + b.w && b.x < d.x + d.w).map((d) => d.y + d.h)) })
  return done
}
export const compact = (boxes: Box[]) => settle(boxes.map((b) => clamp(b)).sort((a, b) => a.y - b.y || a.x - b.x))
/** The leading edge decides: a tile swaps once that edge passes a neighbour's middle, however tall either is. */
export function moveBox(boxes: Box[], id: string, x: number, y: number): Box[] {
  const down = y > (boxes.find((b) => b.id === id)?.y ?? y), key = (b: Box) => (b.id !== id ? mid(b) : down ? b.y + b.h : b.y)
  return settle(boxes.map((b) => clamp(b.id === id ? { ...b, x, y } : b)).sort((a, b) => key(a) - key(b) || (a.id === id ? -1 : b.id === id ? 1 : a.x - b.x)))
}
/** Resizing keeps the reading order; only what is below gives way. */
export const resizeBox = (boxes: Box[], id: string, w: number, h: number): Box[] => settle([...boxes].sort((a, b) => a.y - b.y || a.x - b.x).map((b) => (b.id === id ? clamp({ ...b, w: Math.min(w, COLS - b.x), h }, 2) : b)))
/** First gap that fits, scanning rows from the top. */
export function findSpace(boxes: Box[], w: number, h: number): { x: number; y: number } {
  const bottom = Math.max(0, ...boxes.map((b) => b.y + b.h))
  for (let y = 0; y <= bottom; y++) for (let x = 0; x + w <= COLS; x++) if (!boxes.some((b) => b.x < x + w && x < b.x + b.w && b.y < y + h && y < b.y + b.h)) return { x, y }
  return { x: 0, y: bottom }
}
/** Where something carried over the grid would go: the cell under the pointer, with the thing held at its top left. */
export const cellAt = (at: { x: number; y: number }, grid: { left: number; top: number; width: number }, gap: number, row: number, w: number) => ({ x: Math.max(0, Math.min(COLS - w, Math.floor((at.x - grid.left) / ((grid.width + gap) / COLS)))), y: Math.max(0, Math.floor((at.y - grid.top) / (row + gap))) })
/** Puts a new tile among the others. Without a place it takes the first gap and nothing else moves. */
export function put(boxes: Box[], w: number, h: number, at?: { x: number; y: number } | null): { box: { x: number; y: number; w: number; h: number }; rest: Box[] } {
  const on = compact(boxes); if (!at) return { box: { ...findSpace(on, w, h), w, h }, rest: on }
  const all = moveBox([...on, { id: 'new', ...at, w, h }], 'new', at.x, at.y), { id: _, ...box } = all.find((b) => b.id === 'new')!; return { box, rest: all.filter((b) => b.id !== 'new') }
}
export const changed = (before: Box[], after: Box[]) => after.filter((a) => { const b = before.find((x) => x.id === a.id); return !b || b.x !== a.x || b.y !== a.y || b.w !== a.w || b.h !== a.h })
