import { expect, it } from 'vitest'
import { choices, mergeValues, show, type FieldPair } from './duplicates'
import { tally, type TablePreview } from './import-map'
const f = (field: string, keep: unknown, remove: unknown, result: unknown): FieldPair => ({ field, keep, remove, result, same: false })
it('offers both only when the engine joined them', () => {
  expect(choices(f('phone', null, '1', '1'))).toEqual({ options: ['keep', 'remove'], suggested: 'remove' }); expect(choices(f('name', 'A', 'B', 'A')).suggested).toBe('keep'); expect(choices(f('tags', ['a'], ['b'], ['a', 'b']))).toEqual({ options: ['keep', 'remove', 'both'], suggested: 'both' })
})
it('sends only what differs from the suggestion', () => {
  const fields = [f('name', 'A', 'B', 'A'), f('phone', null, '1', '1'), f('custom.tier', 'x', 'y', 'x'), f('tags', ['a'], ['b'], ['a', 'b'])]
  expect(mergeValues(fields, {})).toEqual({}); expect(mergeValues(fields, { name: 'keep', phone: 'keep', 'custom.tier': 'remove', tags: 'remove' })).toEqual({ phone: null, custom: { tier: 'y' }, tags: ['b'] })
})
it('writes any value as text', () => { expect(show(['a', 'b'])).toBe('a, b'); expect(show({ line1: '1 High St', city: '' })).toBe('1 High St'); expect(show(false)).toBe('No'); expect(show('id', 'Name')).toBe('Name') })
it('adds up decisions about unsure rows', () => {
  const row = (n: number) => ({ row: n, title: '', candidates: [] }), p = { existing: 'update', new: 5, matched: 2, unsure: 4, in_file: 1, skipped: 0, unsure_rows: [row(1), row(2), row(3), row(4)] } as unknown as TablePreview
  expect(tally(p)).toMatchObject({ new: 5, unsure: 4, adds: 9, out: 0 }); expect(tally(p, { 1: 'create', 2: 'skip', 3: 'row:1', 99: 'skip' })).toMatchObject({ new: 6, matched: 2, in_file: 2, unsure: 1, skipped: 1, adds: 7 }); expect(tally(p, { 1: 'uuid' }, 'skip')).toMatchObject({ matched: 3, adds: 5, out: 3 })
})
