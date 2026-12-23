import { contractDates } from './calendar'
import { describe, expect, it } from 'vitest'
import { guess, parseCsv, toRows } from './bulk'
import { customKeys, lookup, nodeIds, variablesIn } from './content'
import { clamp, fault, freeSpot, inOrder, resize, snap, visible } from './fields'
import type { Field } from './types'
const f = (p: Partial<Field>): Field => ({ id: 'a', recipient_id: 'r', kind: 'text', label: 'A', required: true, ...p })
describe('placing fields', () => {
  it('keeps boxes on the page', () => { expect(clamp({ x: 0.95, y: -1, w: 0.2, h: 0.1 })).toEqual({ x: 0.8, y: 0, w: 0.2, h: 0.1 }); expect(resize({ x: 0.9, y: 0, w: 0.05, h: 0.1 }, 1, -1)).toEqual({ x: 0.9, y: 0, w: expect.closeTo(0.1), h: 0.008 }) })
  it('snaps to a neighbour only when close', () => { const o = { x: 0.1, y: 0.1, w: 0.2, h: 0.05 }; const s = snap({ x: 0.104, y: 0.5, w: 0.3, h: 0.05 }, [o], 0.01, 0.01); expect(s.box.x).toBeCloseTo(0.1); expect(s.gx).toBeCloseTo(0.1); expect(s.gy).toBeNull(); expect(snap({ x: 0.55, y: 0.5, w: 0.3, h: 0.05 }, [o], 0.01, 0.01).gx).toBeNull() })
  it('finds a free spot', () => { const o = { x: 0.1, y: 0.1, w: 0.2, h: 0.05 }; const p = freeSpot(o, [o]); expect(p.y).toBeGreaterThanOrEqual(0.15) })
  it('leads through the pages in reading order', () => { expect(inOrder([f({ id: 'c', page: 2, y: 0.1, x: 0 }), f({ id: 'b', page: 1, y: 0.501, x: 0.6 }), f({ id: 'a', page: 1, y: 0.503, x: 0.1 })]).map((x) => x.id)).toEqual(['a', 'b', 'c']) })
})
describe('answers', () => {
  it('follows conditions, also through hidden fields', () => {
    const all = [f({ id: 'a', kind: 'checkbox' }), f({ id: 'b', condition: { field_id: 'a', op: 'equals', value: true } }), f({ id: 'c', condition: { field_id: 'b', op: 'filled' } })]
    expect(visible(all[1]!, all, { a: true })).toBe(true); expect(visible(all[1]!, all, { a: false })).toBe(false); expect(visible(all[2]!, all, { a: false, b: 'x' })).toBe(false); expect(visible(all[2]!, all, { a: true, b: 'x' })).toBe(true)
    const loop = [f({ id: 'a', condition: { field_id: 'b', op: 'equals', value: 1 } }), f({ id: 'b', condition: { field_id: 'a', op: 'equals', value: 1 } })]; expect(visible(loop[0]!, loop, { a: 1, b: 1 })).toBe(false)
  })
  it('names what is wrong', () => { expect(fault(f({}), '')).toBe('required'); expect(fault(f({ required: false }), '')).toBeNull(); expect(fault(f({ kind: 'email' }), 'x')).toBe('email'); expect(fault(f({ kind: 'number', validation: { min: 3 } }), '2')).toBe('min'); expect(fault(f({ validation: { pattern: '[A-Z]{2}' } }), 'ab')).toBe('pattern'); expect(fault(f({ validation: { pattern: '(' } }), 'ab')).toBeNull(); expect(fault(f({ kind: 'checkbox' }), false)).toBe('required') })
})
describe('content', () => {
  const doc = { type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Hi {{contact.name}} and {{ custom.scope }}' }, { type: 'field', attrs: { id: 'n1' } }] }] }
  it('finds variables and fields', () => { expect(variablesIn(doc)).toEqual(['contact.name', 'custom.scope']); expect(customKeys(doc)).toEqual(['scope']); expect(nodeIds(doc)).toEqual(['n1']) })
  it('looks up what they will say', () => { const k = { today: 'T', contact: { id: '1', name: 'Ana' }, custom: { scope: 'All' } }; expect(lookup('contact.name', k)).toBe('Ana'); expect(lookup('custom.scope', k)).toBe('All'); expect(lookup('company.name', k)).toBeNull() })
})
describe('bulk send', () => {
  const roles = [{ key: 'client' }], targets = [{ key: 'role:client.name', label: 'Client name' }, { key: 'role:client.email', label: 'Client email' }, { key: 'value:scope', label: 'Scope' }]
  it('reads quoted cells and semicolons', () => { expect(parseCsv('\uFEFFName;Note\r\n"A ""B""";"x;y\nz"\r\n\r\n').rows).toEqual([['A "B"', 'x;y\nz']]) })
  it('matches columns by name and builds rows', () => { const c = parseCsv('email,name,scope\na@b.co,Ana,Design'); const m = guess(c.head, targets); expect(m).toEqual({ 'role:client.name': 1, 'role:client.email': 0, 'value:scope': 2 }); expect(toRows(c.rows, m, roles)).toEqual([{ recipients: [{ role_key: 'client', name: 'Ana', email: 'a@b.co' }], values: { scope: 'Design' } }]) })
})

it('puts notice, end and duties of a contract in order', () => {
  const a = [{ id: '1', title: 'Care plan', end_date: '2027-03-31', notice_days: 30, auto_renew: true, renewal_months: 12 }, { id: '2', title: 'Later', end_date: '2029-01-01' }], o = [{ id: '3', title: 'Report', due_date: '2027-03-10', agreement_id: '1' }]
  expect(contractDates(a, o, '2027-12-31').map((x) => [x.on, x.what])).toEqual([['2027-03-01', 'Last day to stop the renewal'], ['2027-03-10', 'Report'], ['2027-03-31', 'Renews for 12 months']])
})
