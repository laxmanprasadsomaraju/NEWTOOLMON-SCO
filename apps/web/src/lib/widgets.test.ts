import { describe, expect, it } from 'vitest'
import type { FieldDef } from './fields'
import { bucketLabel, dashFilter, defaultDate, drillFilter, embedUrl, missing, previous, rangeOf, toChart, total, type Query } from './widgets'
const f = (key: string, kind: FieldDef['kind']): FieldDef => ({ key, label: key, kind }), now = new Date(2026, 4, 14); const lab = (_: string, v: unknown) => String(v ?? 'None')
const cols = [{ key: 'a', label: 'A' }, { key: 'value', label: 'Total' }]
describe('periods', () => {
  it('resolves presets and the period before', () => { expect(rangeOf({ period: 'this_week' }, now)).toEqual({ from: '2026-05-11', to: '2026-05-17' }); expect(rangeOf({ period: 'this_quarter' }, now)).toEqual({ from: '2026-04-01', to: '2026-06-30' }); expect(rangeOf({ period: 'custom', from: '2026-02-01', to: '2026-01-01' }, now)).toBeNull(); expect(previous({ from: '2026-03-01', to: '2026-03-31' })).toEqual({ from: '2026-01-29', to: '2026-02-28' }) })
})
describe('dashboard filters', () => {
  const fields = [f('created_at', 'date'), f('due_date', 'date'), f('issue_date', 'date'), f('owner_id', 'user'), f('created_by', 'user')]
  it('uses fields the source has and says what it skipped', () => { expect(defaultDate(fields)).toBe('issue_date'); const r = dashFilter({ users: ['u'], project_id: 'p' }, { from: '2026-01-01', to: '2026-01-31' }, fields, {}); expect(r.filter).toEqual({ and: [{ field: 'issue_date', op: 'between', value: ['2026-01-01', '2026-01-31'] }, { field: 'owner_id', op: 'in', value: ['u'] }] }); expect(r.skipped).toEqual(['project']) })
  it('covers the whole last day for timestamps', () => expect(dashFilter({}, { from: '2026-01-01', to: '2026-01-31' }, [f('created_at', 'date')], {}).filter).toMatchObject({ value: ['2026-01-01', '2026-01-31T23:59:59Z'] }))
})
describe('charts', () => {
  it('pivots a second group into series and folds the tail', () => {
    const rows = Array.from({ length: 8 }, (_, i) => ({ a: 'x', b: `b${i}`, value: 10 - i })), c = toChart({ columns: [{ key: 'a', label: 'A' }, { key: 'b', label: 'B' }, { key: 'value', label: 'V' }], rows }, ['a', 'b'], lab)
    expect(c.series).toHaveLength(6); expect(c.series.at(-1)!.label).toBe('Other'); expect(c.rows).toEqual([{ label: 'x', _raw: 'x', s0: 10, s1: 9, s2: 8, s3: 7, s4: 6, other: 12 }])
  })
  it('keeps the raw value for drill-down', () => expect(toChart({ columns: cols, rows: [{ a: null, value: 2 }] }, ['a'], lab).rows[0]).toMatchObject({ label: 'None', value: 2, _raw: null }))
  it('totals rows or a bare value', () => { expect(total({ columns: cols, rows: [{ value: 2 }, { value: '3' }] })).toBe(5); expect(total({ value: 7 })).toBe(7) })
})
describe('drill-down', () => {
  const q: Query = { source: 'deals', measure: { agg: 'count' }, group_by: [{ field: 'expected_close', bucket: 'quarter' }], filter: { field: 'a', op: 'eq', value: 1 } }
  it('narrows to the clicked group', () => { expect(drillFilter(q, '2026-04-01')).toEqual({ and: [q.filter, { field: 'expected_close', op: 'between', value: ['2026-04-01', '2026-06-30'] }] }); expect(drillFilter({ ...q, filter: {}, group_by: [{ field: 'owner_id' }] }, null)).toEqual({ field: 'owner_id', op: 'empty' }) })
  it('labels buckets', () => { expect(bucketLabel('2026-04-01', 'quarter')).toBe('Q2 26'); expect(bucketLabel('odd', 'day')).toBe('odd') })
})
it('says what a widget still needs', () => { expect(missing('stacked_bar', { query: { source: 'deals', measure: { agg: 'count' }, group_by: [{ field: 'x' }] } })).toBe('Choose a second grouping'); expect(missing('number', { query: { source: 'deals', measure: { agg: 'sum' } } })).toBe('Choose the field to measure'); expect(missing('bar', { metric: 'm' })).toBe('Choose what to group by'); expect(missing('text', {})).toBeNull(); expect(embedUrl('javascript:alert(1)')).toBeNull(); expect(embedUrl('http://x.y')).toBeNull() })
