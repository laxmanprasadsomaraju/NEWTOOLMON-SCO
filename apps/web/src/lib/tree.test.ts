import { describe, expect, it } from 'vitest'
import { buildTree, dropTarget, flatten } from './tree'
const r = (id: string, parent_id: string | null = null, position = 0) => ({ id, parent_id, position })
describe('tree', () => {
  it('nests, and keeps orphans and cycles visible', () => {
    const t = buildTree([r('a'), r('b', 'a'), r('c', 'gone'), r('x', 'y'), r('y', 'x')])
    expect(flatten(t, () => true).map((n) => `${n.row.id}${n.depth}`)).toEqual(['a0', 'b1', 'c0', 'x0', 'y1'])
    expect(flatten(t, () => false).map((n) => n.row.id)).toEqual(['a', 'c', 'x'])
  })
  it('computes drop positions and refuses to nest a page inside itself', () => {
    const rows = [r('a', null, 1), r('b', null, 2), r('c', null, 3), r('k', 'a', 1)]
    expect(dropTarget(rows, 'c', 'b', 'before')).toEqual({ parent_id: null, position: 1.5 })
    expect(dropTarget(rows, 'a', 'c', 'after')).toEqual({ parent_id: null, position: 4 })
    expect(dropTarget(rows, 'b', 'a', 'inside')).toEqual({ parent_id: 'a', position: 2 })
    expect(dropTarget(rows, 'a', 'k', 'inside')).toBeNull()
  })
})
