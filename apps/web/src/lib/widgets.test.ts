import { describe, expect, it } from 'vitest'
import type { FieldDef } from './fields'
import { bucketLabel, choose, chosenFor, defaultDate, embedUrl, fillTime, free, held, isSet, missing, rangeOf, sandbox, toChart, total, USUAL } from './widgets'
const f = (key: string, kind: FieldDef['kind']): FieldDef => ({ key, label: key, kind }), now = new Date(2026, 4, 14); const lab = (_: string, v: unknown) => String(v ?? 'None')
const cols = [{ key: 'a', label: 'A' }, { key: 'value', label: 'Total' }]
describe('periods', () => {
  it('resolves presets', () => { expect(rangeOf({ period: 'this_week' }, now)).toEqual({ from: '2026-05-11', to: '2026-05-17' }); expect(rangeOf({ period: 'this_quarter' }, now)).toEqual({ from: '2026-04-01', to: '2026-06-30' }); expect(rangeOf({ period: 'custom', from: '2026-02-01', to: '2026-01-01' }, now)).toBeNull() })
})
describe('dashboard filters', () => {
  it('picks the date a source goes by', () => expect(defaultDate([f('created_at', 'date'), f('due_date', 'date'), f('issue_date', 'date')])).toBe('issue_date'))
  it('keeps the usual filters where saved dashboards have them, and others by key', () => {
    const client = { key: 'client', kind: 'record' as const, of: 'companies', label: 'Client' }, [, people, project] = USUAL as [never, (typeof USUAL)[0], (typeof USUAL)[0]]
    let x = choose({}, people, ['u']); x = choose(x, project, ['p']); x = choose(x, client, ['c', 'd']); expect(x).toEqual({ users: ['u'], project_id: 'p', more: { client: ['c', 'd'] } }); expect(chosenFor(x, project)).toEqual(['p'])
    x = choose(x, project, ['p', 'q']); expect(x.project_id).toBeUndefined(); expect(chosenFor(x, project)).toEqual(['p', 'q']); x = choose(choose(choose(x, project, []), client, []), people, []); expect(isSet(x)).toBe(false); expect(isSet({ period: 'this_week' })).toBe(true)
  })
})
describe('charts', () => {
  it('pivots a second group into series and folds the tail', () => {
    const rows = Array.from({ length: 8 }, (_, i) => ({ a: 'x', b: `b${i}`, value: 10 - i })), c = toChart({ columns: [{ key: 'a', label: 'A' }, { key: 'b', label: 'B' }, { key: 'value', label: 'V' }], rows }, ['a', 'b'], lab)
    expect(c.series).toHaveLength(6); expect(c.series.at(-1)!.label).toBe('Other'); expect(c.rows).toEqual([{ label: 'x', _raw: 'x', s0: 10, s1: 9, s2: 8, s3: 7, s4: 6, other: 12 }])
  })
  it('keeps the raw value for drill-down', () => expect(toChart({ columns: cols, rows: [{ a: null, value: 2 }] }, ['a'], lab).rows[0]).toMatchObject({ label: 'None', value: 2, _raw: null }))
  it('totals rows or a bare value', () => { expect(total({ columns: cols, rows: [{ value: 2 }, { value: '3' }] })).toBe(5); expect(total({ value: 7 })).toBe(7) })
})
describe('time', () => {
  it('labels buckets', () => { expect(bucketLabel('2026-Q2', 'quarter')).toBe('Q2 26'); expect(bucketLabel('2026-04', 'month')).toBe('Apr 26'); expect(bucketLabel('odd', 'day')).toBe('odd') })
  it('shows stretches without anything', () => { expect(fillTime([{ _raw: '2026-01', v: 1 }, { _raw: '2026-04', v: 2 }], 'month', { v: 0 }).map((r) => [r._raw, (r as { v: number }).v])).toEqual([['2026-01', 1], ['2026-02', 0], ['2026-03', 0], ['2026-04', 2]]); expect(fillTime([{ _raw: '2025-Q4' }, { _raw: '2026-Q2' }], 'quarter', {}).map((r) => r._raw)).toEqual(['2025-Q4', '2026-Q1', '2026-Q2']); expect(fillTime([{ _raw: '2026-03-23' }, { _raw: '2026-04-06' }], 'week', {})).toHaveLength(3) })
})
it('says what a widget still needs', () => { expect(missing('stacked_bar', { query: { source: 'deals', measure: { agg: 'count' }, group_by: [{ field: 'x' }] } })).toBe('Choose a second grouping'); expect(missing('number', { query: { source: 'deals', measure: { agg: 'sum' } } })).toBe('Choose the field to measure'); expect(missing('bar', { metric: 'm' })).toBe('Choose what to group by'); expect(missing('text', {})).toBeNull(); expect(embedUrl('javascript:alert(1)')).toBeNull(); expect(embedUrl('http://x.y')).toBeNull() })
describe('locked filters', () => {
  const client = { key: 'client', kind: 'record' as const, of: 'companies', label: 'Client', locked: true }, own = { period: 'this_month', more: { client: ['a'] } }, controls = [{ ...USUAL[0]!, locked: true }, client, USUAL[1]!]
  it('keep their value whatever an address says', () => { expect(held({ period: 'custom', from: '2020-01-01', to: '2030-01-01', users: ['x'], more: { client: ['b'] } }, controls, own)).toEqual({ period: 'this_month', users: ['x'], more: { client: ['a'] } }) })
  it('don’t count as chosen', () => { expect(isSet(free(own, controls))).toBe(false); expect(isSet(free({ ...own, users: ['x'] }, controls))).toBe(true) })
})
it('keeps pages inside their frame', () => { expect(sandbox('https://maps.example/a', 'app.example')).toContain('allow-same-origin'); expect(sandbox('https://app.example/x', 'app.example')).not.toContain('allow-same-origin'); expect(sandbox('https://maps.example/a', 'app.example')).not.toContain('navigation') })
