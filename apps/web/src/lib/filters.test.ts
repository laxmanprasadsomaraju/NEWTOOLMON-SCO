import { describe, expect, it } from 'vitest'
import { both, parseFlat, toFilter, withinKey } from './filters'
const c = { field: 'status', op: 'in' as const, value: ['a'] }
describe('filters', () => {
  it('round-trips flat filters and refuses to flatten nested ones', () => { expect(parseFlat({ or: [c] })).toEqual({ join: 'or', conds: [c] }); expect(toFilter(parseFlat({ or: [c] })!)).toEqual({ or: [c] }); expect(parseFlat({ and: [{ or: [c] }] })).toBeNull(); expect(parseFlat({ not: c })).toBeNull(); expect(parseFlat({})).toEqual({ join: 'and', conds: [] }) })
  it('ignores unfinished rows but keeps zero, false and valueless checks', () => { expect(toFilter({ join: 'and', conds: [{ field: 'a', op: 'eq', value: '' }, { field: 'b', op: 'in', value: [] }] })).toEqual({}); expect((toFilter({ join: 'and', conds: [{ field: 'a', op: 'eq', value: 0 }, { field: 'b', op: 'eq', value: false }, { field: 'c', op: 'empty' }] }) as { and: unknown[] }).and).toHaveLength(3) })
  it('combines', () => { expect(both({}, c, null)).toEqual(c); expect(both(c, c)).toEqual({ and: [c, c] }) })
  it('recognises relative dates', () => { expect(withinKey({ next_days: 7 })).toBe('next_7'); expect(withinKey('nope')).toBeNull() })
})
