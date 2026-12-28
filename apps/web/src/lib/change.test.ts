import { describe, expect, it } from 'vitest'
import { calls, MOST, ofField, readText, same, stay, type Want } from './change'
import type { Names } from './boards/types'

const names: Names = { users: new Map([['u1', 'Ann Berg'], ['u2', 'Bo'], ['u3', 'Bo']]), teams: new Map(), tags: new Map(), labels: {} as never, me: 'u1' }
const want = (id: string, value: unknown, was: unknown = null, table = 'deals', field = 'value'): Want => ({ row: id, key: field, at: { id, table, field }, value, was })
describe('changing values in a report', () => {
  it('asks once for a linked record that several lines show', () => {
    const l = calls([{ ...want('c1', 'Retail', 'Food', 'companies', 'industry'), row: 'd1' }, { ...want('c1', 'Retail', 'Food', 'companies', 'industry'), row: 'd2' }, want('d1', 5, 4)])
    expect(l).toEqual([{ table: 'companies', update: [{ id: 'c1', industry: 'Retail' }], was: [{ id: 'c1', industry: 'Food' }] }, { table: 'deals', update: [{ id: 'd1', value: 5 }], was: [{ id: 'd1', value: 4 }] }])
  })
  it('puts several fields of one record together and splits what is too much', () => {
    expect(calls([want('a', 1), want('a', 'x', 'y', 'deals', 'name')])[0]!.update).toEqual([{ id: 'a', value: 1, name: 'x' }])
    expect(calls(Array.from({ length: MOST + 1 }, (_, i) => want(`${i}`, 1))).map((c) => c.update.length)).toEqual([MOST, 1])
  })
  it('reads what is pasted and refuses what it can’t read', async () => {
    const f = (type: string, name = 'x', of?: string | string[], required = false) => ofField({ name, type, of, required, readonly: false } as never)
    expect(await readText(f('money'), '€ 1.234,50', names)).toEqual({ ok: true, value: 1234.5 })
    expect(await readText(f('int', 'minutes'), '1:30', names)).toEqual({ ok: true, value: 90 })
    expect(await readText(f('int'), '1.5', names)).toEqual({ ok: false })
    expect(await readText(f('date'), '2026-05-04', names)).toEqual({ ok: true, value: '2026-05-04' })
    expect(await readText(f('enum', 'status', ['on_hold', 'won']), 'On hold', names)).toMatchObject({ value: 'on_hold' })
    expect(await readText(f('enum', 'status', ['on_hold']), 'nope', names)).toEqual({ ok: false })
    expect(await readText(f('ref', 'owner_id', 'users'), 'ann berg', names)).toMatchObject({ value: 'u1' })
    expect(await readText(f('ref', 'owner_id', 'users'), 'Bo', names)).toEqual({ ok: false })
    expect(await readText(f('text', 'name', undefined, true), ' ', names)).toEqual({ ok: false })
    expect(await readText(f('text'), '', names)).toMatchObject({ value: null })
  })
  it('knows the same value written in another way', () => { expect(same(null, '')).toBe(true); expect(same('12.50', 12.5)).toBe(true); expect(same(0, null)).toBe(false); expect(same('a', 'b')).toBe(false); expect(same([], null)).toBe(true) })
  it('keeps a changed line that no longer fits the filter where it stood', () => {
    const id = (r: { id: string }) => r.id, r = (s: string) => [...s].map((x) => ({ id: x })); const k = stay(r('abc'), r('ac'), id, new Set(['b'])); expect(k.rows.map(id)).toEqual(['a', 'b', 'c']); expect([...k.gone]).toEqual(['b'])
    expect(stay(r('abc'), r('ac'), id, new Set()).rows.map(id)).toEqual(['a', 'c'])
  })
})
