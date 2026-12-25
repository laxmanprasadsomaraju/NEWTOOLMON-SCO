import { describe, expect, it } from 'vitest'
import { around, join, place, towards, without, type XGraph } from './explore'
const n = (id: string, type = 'deal') => ({ id, type, title: id }), e = (from: string, to: string, key = 'k') => ({ from, to, key, name: key, source: { type: 'deal', id: from, field: key } })
const star = (k: number): XGraph => ({ nodes: [n('c', 'company'), ...Array.from({ length: k }, (_, i) => n(`n${i}`, ['deal', 'project', 'contact', 'item'][i % 4]!))], edges: Array.from({ length: k }, (_, i) => e(`n${i}`, 'c')), more: [] })
const apart = (p: Record<string, { x: number; y: number }>) => { const l = Object.values(p); let low = Infinity; for (let i = 0; i < l.length; i++) for (let j = i + 1; j < l.length; j++) low = Math.min(low, Math.hypot(l[i]!.x - l[j]!.x, l[i]!.y - l[j]!.y)); return low }
describe('the graph on screen', () => {
  it('joins answers without doubles, and forgets "more" once it was fetched', () => {
    const a: XGraph = { nodes: [n('c'), n('a')], edges: [e('a', 'c')], more: [{ id: 'c', key: 'k', name: 'k', type: 'deal', label: 'Deals', count: 2, total: 3 }] }, b: XGraph = { nodes: [n('c'), n('a'), n('b'), n('d')], edges: [e('a', 'c'), e('b', 'c'), e('d', 'c')], more: [] }
    const g = join(a, b); expect(g.nodes).toHaveLength(4); expect(g.edges).toHaveLength(3); expect(g.more).toEqual([]); expect(join(g, { nodes: [n('x')], edges: [e('x', 'ghost')] }).edges).toHaveLength(3)
  })
  it('hides kinds but never where it started', () => { const g = without(star(8), new Set(['deal', 'company']), 'c'); expect(g.nodes.map((x) => x.id)).toContain('c'); expect(g.nodes.some((x) => x.type === 'deal')).toBe(false); expect(g.edges.every((x) => g.nodes.some((y) => y.id === x.from))).toBe(true) })
  it('reads a connection from either side', () => { const [x] = around(star(1), 'c'); expect([x!.out, x!.node.id]).toEqual([false, 'n0']) })
  it.each([3, 9, 40, 500])('gives %i records room, quickly', (k) => { const g = star(k), t = performance.now(), p = place(g.nodes, g.edges, 'c'); expect(performance.now() - t).toBeLessThan(1500); expect(Object.keys(p)).toHaveLength(k + 1); expect(p.c).toEqual({ x: 0, y: 0 }); expect(apart(p)).toBeGreaterThan(55) })
  it('leaves what is on screen where it is when more arrives', () => { const g = star(6), p = place(g.nodes, g.edges, 'c'), h = join(g, { nodes: [n('z1'), n('z2')], edges: [e('z1', 'n1'), e('z2', 'n1')] }), q = place(h.nodes, h.edges, 'c', p); for (const k of Object.keys(p)) expect(q[k]).toEqual(p[k]); expect(apart(q)).toBeGreaterThan(50) })
  it('places records without a middle or any connection', () => { const p = place([n('a'), n('b'), n('c')], [], null); expect(apart(p)).toBeGreaterThan(80) })
  it('moves to the record in the direction of the arrow', () => { const p = { a: { x: 0, y: 0 }, b: { x: 200, y: 10 }, c: { x: 90, y: 300 } }; expect(towards(p, 'a', 1, 0)).toBe('b'); expect(towards(p, 'a', 0, 1)).toBe('c'); expect(towards(p, 'a', -1, 0)).toBe(null) })
})
