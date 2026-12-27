import { describe, expect, it } from 'vitest'
import { cellAt, changed, compact, put, findSpace, moveBox, resizeBox, type Box } from './grid'
const b = (id: string, x: number, y: number, w: number, h: number): Box => ({ id, x, y, w, h })
const hits = (bs: Box[]) => bs.some((p, i) => bs.slice(i + 1).some((q) => p.x < q.x + q.w && q.x < p.x + p.w && p.y < q.y + q.h && q.y < p.y + p.h))
const at = (bs: Box[], id: string) => bs.find((x) => x.id === id)!
describe('dashboard grid', () => {
  it('finds the cell under a pointer, inside the page', () => { const g = { left: 100, top: 50, width: 1188 }; expect(cellAt({ x: 100, y: 50 }, g, 12, 76, 3)).toEqual({ x: 0, y: 0 }); expect(cellAt({ x: 420, y: 150 }, g, 12, 76, 3)).toEqual({ x: 3, y: 1 }); expect(cellAt({ x: 5000, y: -20 }, g, 12, 76, 3)).toEqual({ x: 9, y: 0 }) })
  it('makes room for a new tile where it is dropped, and disturbs nothing otherwise', () => { const s = [b('a', 0, 0, 6, 2), b('b', 0, 2, 6, 2)], r = put(s, 6, 2, { x: 0, y: 2 }); expect(r.box).toEqual({ x: 0, y: 2, w: 6, h: 2 }); expect(at(r.rest, 'b').y).toBe(4); expect(hits([...r.rest, { id: 'new', ...r.box }])).toBe(false); expect(put(s, 6, 2)).toEqual({ box: { x: 6, y: 0, w: 6, h: 2 }, rest: s }) })
  it('closes gaps and keeps tiles on the grid', () => { const r = compact([b('a', 0, 5, 6, 2), b('b', 10, 9, 6, 2)]); expect(at(r, 'a').y).toBe(0); expect(at(r, 'b')).toMatchObject({ x: 6, y: 0 }) })
  it('swaps when dragged past a neighbour, in both directions', () => {
    const s = [b('a', 0, 0, 6, 2), b('b', 0, 2, 6, 2)]
    expect(at(moveBox(s, 'a', 0, 3), 'b').y).toBe(0); expect(at(moveBox(s, 'b', 0, 0), 'a').y).toBe(2)
  })
  it('lets a tall tile go above a short one', () => { const s = [b('a', 0, 0, 6, 1), b('t', 0, 1, 6, 6)]; expect(at(moveBox(s, 't', 0, 0), 't').y).toBe(0); expect(at(moveBox(moveBox(s, 't', 0, 0), 't', 0, 1), 'a').y).toBe(0) })
  it('never overlaps', () => { const s = [b('a', 0, 0, 4, 3), b('b', 4, 0, 4, 2), b('c', 8, 0, 4, 4), b('d', 0, 3, 8, 2)]; for (let x = 0; x < 12; x++) for (let y = 0; y < 8; y++) { expect(hits(moveBox(s, 'd', x, y))).toBe(false); expect(hits(resizeBox(s, 'a', x, y))).toBe(false) } })
  it('finds room and reports only what changed', () => { expect(findSpace([b('a', 0, 0, 8, 3)], 4, 3)).toEqual({ x: 8, y: 0 }); expect(findSpace([b('a', 0, 0, 12, 3)], 4, 3)).toEqual({ x: 0, y: 3 }); const s = [b('a', 0, 0, 6, 2), b('z', 6, 0, 6, 2)]; expect(changed(s, resizeBox(s, 'a', 6, 4)).map((x) => x.id)).toEqual(['a']) })
})
