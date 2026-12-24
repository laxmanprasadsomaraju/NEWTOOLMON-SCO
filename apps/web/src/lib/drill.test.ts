import { describe, expect, it } from 'vitest'
import { asRows, deeper, drillCall, drillUrl, readDrill, said, ways, type Drill } from './drill'
const d: Drill = { ask: { report: 'profitability', group_by: 'company', column: 'margin', from: '2026-01-01', to: null }, title: 'Margin', path: [{ field: 'company', value: null }], filter: {}, cols: [] }
describe('drill', () => {
  it('survives an address, and keeps a group without a value', () => { const u = new URL(drillUrl(d), 'http://x'); const r = readDrill(u.searchParams.get('d'))!; expect(r.path).toEqual([{ field: 'company', value: null }]); expect(r.ask).toEqual({ report: 'profitability', group_by: 'company', column: 'margin', from: '2026-01-01' }); expect(r.cols).toBeUndefined() })
  it('refuses what is not a drill', () => { for (const s of [null, '', '{', '{}', '{"ask":{}}', '{"ask":{"query":{}}}']) expect(readDrill(s)).toBeNull() })
  it('becomes one call', () => {
    expect(drillCall(d)).toEqual(['/reports/profitability/drill', { report: { group_by: 'company', from: '2026-01-01' }, column: 'margin', path: d.path, q: undefined, filter: {}, sort: undefined, columns: [], limit: 50, offset: 0 }])
    const q: Drill = { ask: { query: { source: 'deals', measure: { agg: 'count' } } }, title: '', path: [], by: 'created_at:month' }; expect(drillCall(q)[1]).toMatchObject({ group_by: { field: 'created_at', bucket: 'month' } })
    expect(deeper(q, '2026-03').path).toEqual([{ field: 'created_at', bucket: 'month', value: '2026-03' }]); expect(deeper(q, '2026-03').by).toBeUndefined()
  })
  it('offers what is left to group by', () => { const f = (key: string, kind: string, group = true) => ({ key, label: key, kind, group }); expect(ways({ trail: [{ field: 'stage', label: '', value: 1, value_label: '' }], fields: [f('stage', 'option'), f('owner', 'person'), f('value', 'number', false), f('due', 'date')] }).map((w) => w.value)).toEqual(['owner', 'due:month', 'due:quarter', 'due:week', 'due:day']) })
  it('reads dates as people do', () => { expect(said('2026-Q2')).toBe('Q2 2026'); expect(said('2026-03')).toBe('Mar 2026'); expect(said('on_hold')).toBe('On hold'); expect(said('Globex')).toBe('Globex') })
  it('gives rows an id and names', () => { expect(asRows([{ _record: null, a: 1, a_label: 'One' }])[0]).toMatchObject({ id: '0', _labels: { a: 'One' } }) })
})
