import { describe, expect, it } from 'vitest'
import { bounds, layout, mergeGraph } from './graph'
const n = (id: string) => ({ id, type: 'company', title: id }), e = (from: string, to: string) => ({ from, to, key: 'k', name: 'k' })
describe('graph', () => {
  it('merges neighbourhoods without duplicates or dangling edges', () => { const g = mergeGraph({ nodes: [n('a'), n('b')], edges: [e('a', 'b')] }, { nodes: [n('b'), n('c')], edges: [e('a', 'b'), e('b', 'c'), e('c', 'zz')] }); expect(g.nodes).toHaveLength(3); expect(g.edges).toHaveLength(2) })
  it('spreads nodes out and leaves kept ones alone', () => { const p = layout([n('a'), n('b'), n('c')], [e('a', 'b')], { a: { x: 10, y: 20 } }); expect(p.a).toEqual({ x: 10, y: 20 }); expect(Math.hypot(p.b!.x - p.a!.x, p.b!.y - p.a!.y)).toBeGreaterThan(60) })
  it('has sane bounds when empty', () => expect(bounds([]).w).toBeGreaterThan(0))
})
