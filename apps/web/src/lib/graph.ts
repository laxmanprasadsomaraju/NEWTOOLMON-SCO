import { forceCollide, forceLink, forceManyBody, forceSimulation, forceX, forceY } from 'd3-force'
export type GNode = { id: string; type: string; title: string }
export type GEdge = { from: string; to: string; key: string; name: string }
export type Graph = { nodes: GNode[]; edges: GEdge[] }
export type Pos = { x: number; y: number }
const ek = (e: GEdge) => `${e.from}|${e.to}|${e.key}`
/** Adds a neighbourhood to what is already on screen without duplicating nodes or edges. */
export function mergeGraph(a: Graph, b: Graph): Graph {
  const nodes = new Map(a.nodes.map((n) => [n.id, n])); for (const n of b.nodes) nodes.set(n.id, n)
  const edges = new Map(a.edges.map((e) => [ek(e), e])); for (const e of b.edges) if (nodes.has(e.from) && nodes.has(e.to)) edges.set(ek(e), e)
  return { nodes: [...nodes.values()], edges: [...edges.values()] }
}
/** Settles a force layout ahead of drawing. Nodes in `keep` stay put, so expanding one doesn't reshuffle the rest. */
export function layout(nodes: { id: string }[], edges: { from: string; to: string }[], keep: Record<string, Pos> = {}, gap = 130): Record<string, Pos> {
  type N = { id: string; x?: number; y?: number; fx?: number; fy?: number }
  const near = new Map<string, Pos>(); for (const e of edges) { if (keep[e.from]) near.set(e.to, keep[e.from]!); if (keep[e.to]) near.set(e.from, keep[e.to]!) }
  const ns: N[] = nodes.map((n, i) => { const k = keep[n.id], p = near.get(n.id); return k ? { id: n.id, x: k.x, y: k.y, fx: k.x, fy: k.y } : p ? { id: n.id, x: p.x + Math.cos(i * 2.4) * gap, y: p.y + Math.sin(i * 2.4) * gap } : { id: n.id } })
  const has = new Set(nodes.map((n) => n.id)), links = edges.filter((e) => has.has(e.from) && has.has(e.to) && e.from !== e.to).map((e) => ({ source: e.from, target: e.to }))
  forceSimulation(ns).force('link', forceLink<N, { source: string; target: string }>(links).id((n) => n.id).distance(gap * 1.15).strength(0.35)).force('charge', forceManyBody().strength(-gap * 4).distanceMax(gap * 6)).force('hit', forceCollide(gap * 0.52)).force('x', forceX(0).strength(0.05)).force('y', forceY(0).strength(0.08)).stop().tick(260)
  return Object.fromEntries(ns.map((n) => [n.id, { x: n.x ?? 0, y: n.y ?? 0 }]))
}
export function bounds(pos: Pos[], pad = 90) { if (!pos.length) return { x: -300, y: -200, w: 600, h: 400 }; const xs = pos.map((p) => p.x), ys = pos.map((p) => p.y), x = Math.min(...xs) - pad, y = Math.min(...ys) - pad; return { x, y, w: Math.max(...xs) + pad - x, h: Math.max(...ys) + pad - y } }
