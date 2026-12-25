import { forceCollide, forceLink, forceSimulation, forceX, forceY } from 'd3-force'
import type { Pos } from './graph'
/** Records and what connects them, as `GET /graph…` answers. */
export type XNode = { id: string; type: string; title: string; detail?: string | null; url?: string | null; updated_at?: string | null }
export type XEdge = { from: string; to: string; key: string; name: string; source: { type: string; id: string; field: string } }
export type XMore = { id: string; key: string; name: string; type: string; label: string; count: number; total: number }
export type XGraph = { nodes: XNode[]; edges: XEdge[]; more: XMore[]; truncated?: boolean; counts?: { type: string; label: string; count: number }[] }
export const NOTHING: XGraph = { nodes: [], edges: [], more: [] }
export const edgeId = (e: { from: string; to: string; key: string }) => `${e.from}|${e.to}|${e.key}`

/** Adds an answer to what is on screen. What it says about "more" replaces what was said about the same records before. */
export function join(a: XGraph, b: Partial<XGraph>): XGraph {
  const nodes = new Map(a.nodes.map((n) => [n.id, n])), edges = new Map(a.edges.map((e) => [edgeId(e), e])); for (const n of b.nodes ?? []) nodes.set(n.id, n)
  for (const e of b.edges ?? []) if (nodes.has(e.from) && nodes.has(e.to)) edges.set(edgeId(e), e)
  const touched = new Set((b.edges ?? []).flatMap((e) => [`${e.from}|${e.key}`, `${e.to}|${e.key}`])), told = new Set((b.more ?? []).map((m) => `${m.id}|${m.key}`))
  const all = [...a.more.filter((m) => !told.has(`${m.id}|${m.key}`) && !(b.more && touched.has(`${m.id}|${m.key}`) && b.nodes?.[0]?.id === m.id)), ...(b.more ?? [])]
  return { nodes: [...nodes.values()], edges: [...edges.values()], more: all }
}
/** Without the kinds switched off, except for the record everything started from. */
export function without(g: XGraph, hidden: Set<string>, keep?: string | null): XGraph {
  if (!hidden.size) return g; const nodes = g.nodes.filter((n) => n.id === keep || !hidden.has(n.type)), has = new Set(nodes.map((n) => n.id))
  return { nodes, edges: g.edges.filter((e) => has.has(e.from) && has.has(e.to)), more: g.more.filter((m) => has.has(m.id) && !hidden.has(m.type)) }
}
/** What a record is connected to, seen from that record. */
export function around(g: XGraph, id: string): { edge: XEdge; node: XNode; out: boolean }[] {
  const by = new Map(g.nodes.map((n) => [n.id, n])); return g.edges.filter((e) => e.from === id || e.to === id).flatMap((edge) => { const out = edge.from === id, node = by.get(out ? edge.to : edge.from); return node && node.id !== id ? [{ edge, node, out }] : [] })
}

const COL = 112, ROW = 84
/**
 * Places records so the picture stays calm: around the middle, each kind has its own slice, in rows from the inside out. Records found by
 * opening another one fan out behind it. Records already placed never move, so nothing jumps while someone is reading.
 */
export function place(nodes: { id: string; type: string }[], edges: { from: string; to: string }[], centre: string | null, keep: Record<string, Pos> = {}): Record<string, Pos> {
  const at: Record<string, Pos> = {}, by = new Map(nodes.map((n) => [n.id, n])), next = new Map<string, string[]>(); for (const n of nodes) next.set(n.id, [])
  for (const e of edges) if (e.from !== e.to && by.has(e.from) && by.has(e.to)) { next.get(e.from)!.push(e.to); next.get(e.to)!.push(e.from) }
  for (const n of nodes) if (keep[n.id]) at[n.id] = keep[n.id]!
  const start = nodes.length - Object.keys(at).length; if (!start) return at
  /** Fills a slice of a circle, row by row. */
  const fan = (ids: string[], c: Pos, mid: number, wide: number, r0: number) => {
    const sorted = [...ids].sort((a, b) => { const x = by.get(a)!.type, y = by.get(b)!.type; return x < y ? -1 : x > y ? 1 : 0 }); let r = r0, i = 0, row = 0
    while (i < sorted.length) { const n = Math.min(sorted.length - i, Math.max(1, Math.floor((wide * r) / COL) + (wide > 6 ? 0 : 1))), step = wide > 6 ? wide / n : n > 1 ? Math.min(wide / (n - 1), (COL * 1.3) / r) : 0; for (let k = 0; k < n; k++) { const a = mid + (wide > 6 ? (k + (row % 2) / 2) * step : (k - (n - 1) / 2) * step + (sorted.length > n ? (row % 2 ? 0.27 : -0.27) * (step || COL / r) : 0)); at[sorted[i + k]!] = { x: c.x + Math.cos(a) * r, y: c.y + Math.sin(a) * r * 0.86 } } i += n; r += ROW; row++ }
  }
  const from = centre && by.has(centre) ? centre : null, queue: string[] = Object.keys(at)
  if (from && !at[from]) { at[from] = { x: 0, y: 0 }; queue.unshift(from) }
  const grow = () => { while (queue.length) { const id = queue.shift()!, p = at[id]!, fresh = [...new Set(next.get(id)!)].filter((x) => !at[x]); if (!fresh.length) continue
    if (id === from && p.x === 0 && p.y === 0 && !Object.keys(keep).length) slices(fresh, p); else { const busy = next.get(id)!.filter((x) => at[x] && x !== id), o = from && id !== from ? at[from]! : busy[0] ? at[busy[0]]! : { x: p.x - 1, y: p.y }; fan(fresh, p, Math.atan2(p.y - o.y, p.x - o.x) || 0, fresh.length > 14 ? 3.4 : 2.2, 150) }
    queue.push(...fresh) } }
  const slices = (ids: string[], p: Pos) => {
    if (ids.length <= 10) return fan(ids, p, -Math.PI / 2, Math.PI * 2, ids.length < 7 ? 150 : 185)
    const kinds = [...new Set(ids.map((x) => by.get(x)!.type))].sort().map((t) => ids.filter((x) => by.get(x)!.type === t)), share = kinds.map((k) => Math.sqrt(k.length) + 0.6), sum = share.reduce((a, b) => a + b, 0); if (kinds.length === 1) return fan(ids, p, -Math.PI / 2, Math.PI * 2, 170)
    let a = -Math.PI / 2; kinds.forEach((k, i) => { const w = (share[i]! / sum) * Math.PI * 2; fan(k, p, a + w / 2, w * 0.82, 170); a += w })
  }
  grow()
  // Records that hang on nothing placed yet: the best connected first, each with its own around it.
  const alone = from ? [] : nodes.filter((n) => !at[n.id] && !next.get(n.id)!.length).map((n) => n.id), rest = nodes.filter((n) => !at[n.id] && !alone.includes(n.id)).sort((a, b) => next.get(b.id)!.length - next.get(a.id)!.length); let k = Object.keys(at).length ? 1 : 0
  for (const n of rest) { if (at[n.id]) continue; const r = 300 * Math.sqrt(k), t = k * 2.4; at[n.id] = { x: Math.cos(t) * r * 1.25, y: Math.sin(t) * r * 0.8 }; k++; queue.push(n.id); grow() }
  // Move apart what came to lie on top of each other, gently enough that the slices stay.
  type N = { id: string; x: number; y: number; fx?: number; fy?: number }; const ns: N[] = nodes.filter((n) => at[n.id]).map((n) => { const p = at[n.id]!, still = keep[n.id] || n.id === from; return { id: n.id, x: p.x, y: p.y * 1.3, ...(still ? { fx: p.x, fy: p.y * 1.3 } : {}) } })
  const links = from ? [] : edges.filter((e) => by.has(e.from) && by.has(e.to) && e.from !== e.to).map((e) => ({ source: e.from, target: e.to }))
  const s = forceSimulation(ns).force('hit', forceCollide<N>(COL / 2).strength(0.9).iterations(2)).force('x', forceX<N>((n) => at[n.id]!.x).strength(from ? 0.12 : 0.05)).force('y', forceY<N>((n) => at[n.id]!.y * 1.3).strength(from ? 0.12 : 0.03))
  if (links.length) s.force('link', forceLink<N, { source: string; target: string }>(links).id((n) => n.id).distance(120).strength(0.25)); s.stop().tick(nodes.length > 250 ? 60 : 120)
  const out = Object.fromEntries(ns.map((n) => [n.id, keep[n.id] ?? { x: Math.round(n.x), y: Math.round(n.y / 1.3) }]))
  // Records without any connection stand in rows underneath, instead of floating far off.
  if (alone.length) { const l = Object.values(out), low = l.length ? Math.max(...l.map((q) => q.y)) + ROW * 1.5 : 0, mid = l.length ? (Math.min(...l.map((q) => q.x)) + Math.max(...l.map((q) => q.x))) / 2 : 0, per = Math.max(6, Math.ceil(Math.sqrt(nodes.length) * 1.4)); alone.forEach((id, i) => { const row = Math.floor(i / per), n = Math.min(per, alone.length - row * per); out[id] = { x: Math.round(mid + ((i % per) - (n - 1) / 2) * COL), y: Math.round(low + row * ROW) } }) }
  return out
}
/** The nearest record in a direction, for the arrow keys: straight ahead counts more than close by. */
export function towards(at: Record<string, Pos>, id: string, dx: number, dy: number): string | null {
  const p = at[id]; if (!p) return Object.keys(at)[0] ?? null; let best: string | null = null, low = Infinity
  for (const [k, q] of Object.entries(at)) { if (k === id) continue; const x = q.x - p.x, y = q.y - p.y, on = x * dx + y * dy, off = Math.abs(x * dy - y * dx); if (on <= 4 || off > on * 2.2) continue; const d = on + off * 2; if (d < low) { low = d; best = k } }
  return best
}
