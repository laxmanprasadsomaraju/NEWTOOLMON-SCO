/**
 * Optimistic edits live beside the query cache, not in it. What you see is
 *   server rows → newer copies returned by our own writes → edits still in flight,
 * so a background refetch can never flicker an edit away, and a failed write rolls back by dropping its layer.
 */
import { create } from 'zustand'
import type { Cells, Item } from './types'

export type Patch = { name?: string; group_id?: string | null; parent_id?: string | null; position?: number; cells?: Cells; description?: unknown }
type Op = { n: number; id: string; patch: Patch }
export type Layers = { ops: Op[]; fresh: Map<string, Item>; added: Map<string, { item: Item; at: number }>; gone: Set<string> }
type State = Layers & { labels: Map<string, string> }
export const useOverlay = create<State>(() => ({ ops: [], fresh: new Map(), added: new Map(), gone: new Set(), labels: new Map() }))
const { getState: get, setState: set } = useOverlay
let seq = 0

export const applyPatch = (i: Item, p: Patch): Item => { const { cells, ...rest } = p; if (!cells) return { ...i, ...rest }; const next = { ...i.cells }; for (const [k, v] of Object.entries(cells)) if (v === null || v === undefined) delete next[k]; else next[k] = v; return { ...i, ...rest, cells: next } }
/** Applies patches immediately; call the returned function when the server has answered, either way. */
export function pend(list: { id: string; patch: Patch }[]) { const ops = list.map((x) => ({ n: ++seq, ...x })), mine = new Set(ops.map((o) => o.n)); set((s) => ({ ops: [...s.ops, ...ops] })); return () => set((s) => ({ ops: s.ops.filter((o) => !mine.has(o.n)) })) }
export function keepFresh(items: Item[]) {
  set((s) => { const fresh = new Map(s.fresh); for (const i of items) { fresh.delete(i.id); fresh.set(i.id, i) } while (fresh.size > 2000) fresh.delete(fresh.keys().next().value!); return { fresh } })
  addLabels(Object.assign({}, ...items.map((i) => i.labels ?? {})) as Record<string, string>)
}
export function addLabels(l?: Record<string, string>) { if (!l) return; const cur = get().labels, news = Object.entries(l).filter(([k, v]) => cur.get(k) !== v); if (news.length) set({ labels: new Map([...cur, ...news]) }) }
export const addLocal = (item: Item) => set((s) => ({ added: new Map(s.added).set(item.id, { item, at: Date.now() }) }))
export const dropLocal = (id: string) => set((s) => { const added = new Map(s.added); added.delete(id); return { added } })
export const hide = (ids: string[]) => set((s) => ({ gone: new Set([...s.gone, ...ids]) }))
export const show = (ids: string[]) => set((s) => { const gone = new Set(s.gone); ids.forEach((i) => gone.delete(i)); return { gone } })

const newer = (a: Item, b: Item) => a.version > b.version || (a.version === b.version && a.updated_at > b.updated_at)
/** `scope` picks which locally created rows belong in this list; `at` is when the server list was read. */
export function overlay(server: Item[], s: Layers, at = 0, scope: (i: Item) => boolean = () => false): Item[] {
  const patches = new Map<string, Patch[]>(); for (const o of s.ops) { const l = patches.get(o.id); if (l) l.push(o.patch); else patches.set(o.id, [o.patch]) }
  const have = new Set<string>(), out: Item[] = []
  const add = (row: Item) => { const f = s.fresh.get(row.id), base = f && newer(f, row) ? f : row, p = patches.get(row.id); have.add(row.id); if (!s.gone.has(row.id)) out.push(p ? p.reduce(applyPatch, base) : base) }
  server.forEach(add); for (const { item, at: t } of s.added.values()) if (!have.has(item.id) && t >= at && scope(item)) add(item)
  return out
}
