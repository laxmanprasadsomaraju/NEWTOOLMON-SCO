import { describe, expect, it } from 'vitest'
import { both, letter, parse, read, simple, spell, toFilter, withinKey, without, type Bracket } from './filters'
const c = { field: 'status', op: 'in' as const, value: ['a'] }
describe('filters', () => {
  it('takes any filter apart and puts it together again', () => { for (const f of [{ or: [c] }, { and: [{ or: [c, c] }, c] }, { and: [{ not: c }] }]) expect(toFilter(parse(f as never)!)).toEqual(f); expect(toFilter(parse(c)!)).toEqual({ and: [c] }); expect(parse({})!.conds).toEqual([]); expect(parse({ and: ['x'] } as never)).toBeNull() })
  it('ignores unfinished rows but keeps zero, false and valueless checks', () => { const of = (conds: object[]) => toFilter({ conds: conds as never, tree: { op: 'and', of: conds.map((_, i) => i) } }); expect(of([{ field: 'a', op: 'eq', value: '' }, { field: 'b', op: 'in', value: [] }, { field: 'b', op: 'between', value: [1, ''] }])).toEqual({}); expect((of([{ field: 'a', op: 'eq', value: 0 }, { field: 'b', op: 'eq', value: false }, { field: 'c', op: 'empty' }, { field: 'd', op: 'gt', value: { field: 'e' } }]) as { and: unknown[] }).and).toHaveLength(4) })
  it('reads letters the way it writes them', () => {
    for (const t of ['A', 'A and B', '(A and B) or C', 'A and (B or not C)']) expect(spell(read(t, new Set(t.match(/[A-C]/g)).size) as Bracket)).toBe(t)
    expect(read('a AND b or c', 3)).toEqual({ op: 'or', of: [{ op: 'and', of: [0, 1] }, 2] }); expect(letter(27)).toBe('AB'); expect(simple(read('(A and B) or C', 3) as Bracket)).toBe(true); expect(simple(read('A or not B', 2) as Bracket)).toBe(false)
  })
  it('says what is wrong with the letters', () => { expect(read('A and', 1)).toMatch('missing at the end'); expect(read('(A', 1)).toMatch('closing bracket is missing'); expect(read('A and D', 2)).toMatch('no condition D'); expect(read('A', 2)).toMatch("Condition B isn't used"); expect(read('A B', 2)).toMatch('Write `and` or `or`'); expect(read('A & B', 2)).toMatch("can't be read") })
  it('takes a condition out of its brackets', () => { const f = parse({ or: [{ and: [c, { ...c, field: 'x' }] }, { ...c, field: 'y' }] })!; expect(toFilter(without(f, 0))).toEqual({ or: [{ ...c, field: 'x' }, { ...c, field: 'y' }] }); expect(toFilter(without(without(f, 0), 0))).toEqual({ or: [{ ...c, field: 'y' }] }) })
  it('combines', () => { expect(both({}, c, null)).toEqual(c); expect(both(c, c)).toEqual({ and: [c, c] }) })
  it('recognises relative dates', () => { expect(withinKey({ next_days: 7 })).toBe('next_7'); expect(withinKey('nope')).toBeNull() })
})
