import { describe, expect, it } from 'vitest'
import { chartData, reduce, summarize } from './aggregate'
import { asLink, bucketsFor, cellText, groupKeys, moveBucket, NONE, parseCell, parseNumber, safeUrl, spanOf, spanPatch } from './cells'
import { parseTsv, pasteTargets, toTsv } from './clipboard'
import { addDays, addMonths, dragRange, isoWeek, monthGrid, packLanes, parseDate, parseTime, startOfWeek } from './dates'
import { clean, matches, personFilter, relativeRange, resolveMe, queryLocal } from './filters'
import { checkFormula } from './formula'
import { axisFor, barOf, dateAt, depPath, depType, makesCycle, ticks, xOf } from './gantt'
import { fit, parseLatLng, project, tilesFor, unproject } from './map'
import { layout } from './mindmap'
import { place } from './order'
import { flatten, sectionsOf } from './rows'
import { NO_NAMES, type Column, type ColumnType, type Item, type Names } from './types'
import { UndoStack } from './undo'
import { spread } from './workload'

const col = (type: ColumnType, settings: Column['settings'] = {}, key: string = type): Column => ({ id: key, board_id: 'b', key, name: key, type, description: null, settings, width: 150, position: 0, required: false, uniq: false, locked: false, hidden: false, scope: 'item', view_restricted_to: null })
const item = (cells: Record<string, unknown>, id = 'i', extra: Partial<Item> = {}): Item => ({ id, board_id: 'b', group_id: 'g', parent_id: null, name: id, key: 'T-1', seq: 1, cells, computed: {}, position: 0, version: 1, update_count: 0, file_count: 0, subitem_count: 0, created_at: '2026-01-01T00:00:00Z', created_by: null, updated_at: '2026-01-01T00:00:00Z', ...extra })
const status = col('status', { options: [{ id: 'a', label: 'To do', color: '#111111' }, { id: 'z', label: 'Done', color: '#222222', done: true }] })
const names: Names = { ...NO_NAMES, users: new Map([['u1', 'Ada Lovelace'], ['u2', 'Bo Li']]), teams: new Map([['t1', 'Design']]) }

describe('dates', () => {
  it('does calendar maths without drifting', () => {
    expect(addDays('2026-03-28', 2)).toBe('2026-03-30'); expect(addMonths('2026-01-31', 1)).toBe('2026-02-28'); expect(addMonths('2026-01-15', -1)).toBe('2025-12-15')
    expect(startOfWeek('2026-03-01', 1)).toBe('2026-02-23'); expect(startOfWeek('2026-03-01', 0)).toBe('2026-03-01')
    expect(isoWeek('2026-01-01')).toBe(1); expect(isoWeek('2027-01-01')).toBe(53)
    const g = monthGrid('2026-02-10', 1); expect(g[0]![0]).toBe('2026-01-26'); expect(g.at(-1)!.at(-1)).toBe('2026-03-01')
  })
  it('reads dates people type', () => {
    expect(parseDate('2026-1-5')).toBe('2026-01-05'); expect(parseDate('3 Mar 2026')).toBe('2026-03-03'); expect(parseDate('Mar 3, 2026')).toBe('2026-03-03'); expect(parseDate('+1w', '2026-01-01')).toBe('2026-01-08')
    expect(parseDate('3/4/2026', '2026-01-01', true)).toBe('2026-04-03'); expect(parseDate('3/4/2026', '2026-01-01', false)).toBe('2026-03-04'); expect(parseDate('31/12/2026', '2026-01-01', false)).toBe('2026-12-31')
    expect(parseDate('30 Feb 2026')).toBeNull(); expect(parseDate('soon')).toBeNull(); expect(parseTime('9pm')).toBe('21:00'); expect(parseTime('12am')).toBe('00:00'); expect(parseTime('25:00')).toBeNull()
  })
  it('packs overlapping bars and drags them', () => {
    const r = packLanes([{ start: '2026-01-01', end: '2026-01-03' }, { start: '2026-01-02', end: '2026-01-02' }, { start: '2026-01-04', end: '2026-01-05' }]); expect(r.count).toBe(2); expect(r.lanes.map((l) => l.lane)).toEqual([0, 1, 0])
    expect(dragRange({ start: '2026-01-01', end: '2026-01-03' }, 'move', 2)).toEqual({ start: '2026-01-03', end: '2026-01-05' }); expect(dragRange({ start: '2026-01-01', end: '2026-01-03' }, 'end', -9)).toEqual({ start: '2026-01-01', end: '2026-01-01' })
  })
})
describe('clipboard', () => {
  it('round-trips awkward cells', () => { const d = [['a\tb', 'say "hi"'], ['two\nlines', '']]; expect(parseTsv(toTsv(d))).toEqual(d) })
  it('reads spreadsheet text', () => { expect(parseTsv('a\tb\r\nc\td\r\n')).toEqual([['a', 'b'], ['c', 'd']]); expect(parseTsv('"Hello" she said\tx')).toEqual([['"Hello" she said', 'x']]) })
  it('fills, tiles and clips', () => {
    const lim = { rows: 5, cols: 3 }; expect(pasteTargets([['x']], { row: 0, col: 0, rows: 2, cols: 2 }, lim)).toHaveLength(4)
    expect(pasteTargets([['1'], ['2']], { row: 0, col: 0, rows: 4, cols: 1 }, lim).map((t) => t.text)).toEqual(['1', '2', '1', '2']); expect(pasteTargets([['a', 'b'], ['c', 'd']], { row: 4, col: 2, rows: 1, cols: 1 }, lim)).toEqual([{ row: 4, col: 2, text: 'a' }])
  })
})
describe('cells', () => {
  it('parses numbers in both conventions', () => { expect(parseNumber('1,234.56')).toBe(1234.56); expect(parseNumber('1.234,56 €')).toBe(1234.56); expect(parseNumber('(12)')).toBe(-12); expect(parseNumber('1,5')).toBe(1.5); expect(parseNumber('12,000')).toBe(12000); expect(parseNumber('abc')).toBeNull() })
  it('parses pasted text by type and refuses guesses', () => {
    expect(parseCell(status, 'done', names)).toEqual({ ok: true, value: 'z' }); expect(parseCell(status, 'nope', names)).toEqual({ ok: false }); expect(parseCell(status, '', names)).toEqual({ ok: true, value: null })
    expect(parseCell(col('people'), 'ada lovelace, Design', names)).toEqual({ ok: true, value: [{ id: 'u1', kind: 'user' }, { id: 't1', kind: 'team' }] }); expect(parseCell(col('people'), 'Ada Lovelace, Nobody', names).ok).toBe(false)
    expect(parseCell(col('timeline'), '2026-01-02 – 2026-01-05', names)).toEqual({ ok: true, value: { start: '2026-01-02', end: '2026-01-05' } }); expect(parseCell(col('date'), '2026-01-02 14:30', names)).toEqual({ ok: true, value: { date: '2026-01-02', time: '14:30' } })
    expect(parseCell(col('link'), 'javascript:alert(1)', names).ok).toBe(false); expect(parseCell(col('formula'), '1', names).ok).toBe(false); expect(parseCell(col('country'), 'Germany', names)).toEqual({ ok: true, value: 'DE' })
  })
  it('never makes a script link', () => { expect(safeUrl(' JavaScript:alert(1)')).toBe(''); expect(safeUrl('//evil.test')).toBe(''); expect(safeUrl('/\\evil.test')).toBe(''); expect(safeUrl('example.com/a')).toBe('https://example.com/a'); expect(asLink('email', 'a@b.co')?.href).toBe('mailto:a@b.co') })
  it('reads computed lists and errors', () => { expect(cellText(col('mirror'), [{ item_id: 'x', value: 'z', text: 'Done' }, { item_id: 'y', value: 3 }], names)).toBe('Done, 3'); expect(cellText(col('formula'), { error: 'Division by zero' }, names)).toBe('Error: Division by zero') })
  it('groups items, including several at once and removed options', () => {
    expect(groupKeys(col('people'), item({ people: [{ id: 'u1', kind: 'user' }, { id: 't1', kind: 'team' }] }))).toEqual(['user:u1', 'team:t1']); expect(groupKeys(status, item({ status: 'gone' }))).toEqual([NONE])
    expect(bucketsFor(status, [], names).map((b) => b.key)).toEqual(['a', 'z', NONE])
  })
  it('moves only the dragged person', () => { const c = col('people'), i = item({ people: [{ id: 'u1', kind: 'user' }, { id: 'u2', kind: 'user' }] }); expect(moveBucket(c, i, 'user:u1', { key: 'team:t1', label: '', color: '', value: [{ id: 't1', kind: 'team' }] })).toEqual([{ id: 'u2', kind: 'user' }, { id: 't1', kind: 'team' }]) })
  it('reads and writes spans over one or two columns', () => {
    const a = col('date', {}, 'a'), b = col('date', {}, 'b'), i = item({ a: { date: '2026-01-02', time: '09:00' }, b: { date: '2026-01-05' } }); expect(spanOf(i, a, b)).toEqual({ start: '2026-01-02', end: '2026-01-05' })
    expect(spanPatch(i, { start: '2026-01-03', end: '2026-01-06' }, a, b)).toEqual({ a: { date: '2026-01-03', time: '09:00' }, b: { date: '2026-01-06' } }); expect(spanOf(item({}), a, b)).toBeNull()
  })
})
describe('filters', () => {
  const cols = new Map([status, col('number'), col('date'), col('checkbox')].map((c) => [c.key, c]))
  it('drops incomplete conditions and unknown columns', () => {
    expect(clean({ and: [{ field: 'x', op: 'eq', value: '' }, { or: [] }] })).toEqual({}); expect(clean({ and: [{ field: 'n', op: 'gt', value: 0 }, { field: 'gone', op: 'empty' }] }, new Set(['n']))).toEqual({ field: 'n', op: 'gt', value: 0 })
    expect(clean({ field: 'n', op: 'between', value: [1] })).toEqual({})
  })
  it('matches like the server does', () => {
    expect(matches(item({}), { field: 'status', op: 'not_in', value: ['z'] }, cols)).toBe(true); expect(matches(item({ number: 5 }), { and: [{ field: 'number', op: 'gte', value: '5' }, { field: 'number', op: 'lt', value: 6 }] }, cols)).toBe(true)
    expect(matches(item({ date: { date: '2026-01-08' } }), { field: 'date', op: 'within', value: 'next_week' }, cols, '2026-01-01')).toBe(true); expect(matches(item({}), { field: 'date', op: 'within', value: 'overdue' }, cols)).toBe(false)
    expect(matches(item({}), { field: 'checkbox', op: 'ne', value: true }, cols)).toBe(true); expect(matches(item({}, 'Launch'), { field: 'name', op: 'contains', value: 'LAUN' }, cols)).toBe(true); expect(matches(item({}), { field: 'gone', op: 'eq', value: 1 }, cols)).toBe(false)
  })
  it('knows relative ranges', () => { expect(relativeRange('this_month', '2026-02-10')).toEqual(['2026-02-01', '2026-02-28']); expect(relativeRange({ last_days: 7 }, '2026-01-08')).toEqual(['2026-01-01', '2026-01-08']); expect(relativeRange('bogus')).toBeNull() })
  it('resolves "me" and searches every people column', () => { expect(resolveMe({ and: [{ field: 'p', op: 'in', value: ['me', 'u2'] }] }, 'u1')).toEqual({ and: [{ field: 'p', op: 'in', value: ['u1', 'u2'] }] }); expect(personFilter(['u1'], [col('people', {}, 'a'), col('people', {}, 'b')])).toEqual({ or: [{ field: 'a', op: 'in', value: ['u1'] }, { field: 'b', op: 'in', value: ['u1'] }] }) })
})
describe('gantt', () => {
  const a = axisFor([{ start: '2026-01-05', end: '2026-01-09' }], 'day', '2026-01-07')
  it('maps dates to pixels and back', () => { expect(dateAt(a, xOf(a, '2026-01-05') + 3)).toBe('2026-01-05'); expect(barOf(a, { start: '2026-01-05', end: '2026-01-06' }).w).toBe(80); expect(ticks(a).minor).toHaveLength(a.days); expect(ticks(axisFor([], 'quarter', '2026-05-05')).minor[0]!.label).toMatch(/^Q/) })
  it('survives a mistyped year', () => expect(axisFor([{ start: '0206-01-01', end: '9999-01-01' }], 'day', '2026-01-01').days).toBeLessThan(7400))
  it('routes and types dependencies', () => { expect(depType('end', 'start')).toBe('FS'); expect(depType('start', 'end')).toBe('SF'); expect(depPath({ x: 0, w: 10, y: 10 }, { x: 50, w: 10, y: 40 }, 'FS', 30)).toBe('M10 10H20V40H50'); expect(depPath({ x: 40, w: 10, y: 10 }, { x: 0, w: 10, y: 40 }, 'FS', 30)).toBe('M50 10H60V25H-10V40H0') })
  it('refuses loops', () => { const e = [{ from: 'a', to: 'b' }, { from: 'b', to: 'c' }]; expect(makesCycle(e, 'c', 'a')).toBe(true); expect(makesCycle(e, 'a', 'c')).toBe(false); expect(makesCycle([], 'a', 'a')).toBe(true) })
})
describe('ordering and undo', () => {
  it('places between neighbours, at ends, and renumbers when full', () => {
    const l = [{ id: 'a', position: 1 }, { id: 'b', position: 2 }]; expect(place(l, ['x'], 1)).toEqual([{ id: 'x', position: 1.5 }]); expect(place(l, ['x', 'y'], 2).map((p) => p.position)).toEqual([1026, 2050]); expect(place(l, ['x'], 0)[0]!.position).toBeLessThan(1); expect(place([], ['x'], 0)[0]!.position).toBe(1024)
    expect(place([{ id: 'a', position: 1 }, { id: 'b', position: 1 }], ['x'], 1).map((p) => p.id)).toEqual(['a', 'x', 'b'])
  })
  it('undoes, redoes and forgets redo after a new change', async () => {
    let v = 2; const s = new UndoStack(); const set = (from: number, to: number) => ({ label: `${to}`, undo: () => { v = from }, redo: () => { v = to } }); s.push(set(1, 2)); expect(await s.undo()).toBe('2'); expect(v).toBe(1); await s.redo(); expect(v).toBe(2); await s.undo(); s.push(set(1, 5)); expect(s.canRedo).toBe(false); await s.undo(); expect(await s.undo()).toBeNull()
  })
  it('drops a step that fails', async () => { const s = new UndoStack(); s.push({ label: 'x', undo: () => Promise.reject(new Error('gone')) }); await expect(s.undo()).rejects.toThrow('gone'); expect(s.canUndo).toBe(false) })
})
describe('summaries, charts, workload', () => {
  it('reduces', () => { expect(reduce([3, 1, 2, 10], 'median')).toBe(2.5); expect(reduce([], 'sum')).toBeNull(); expect(reduce([1, 2], 'avg')).toBe(1.5) })
  it('totals any column the way someone chose', () => { const of = (footer: string) => summarize({ ...status, settings: { ...status.settings, footer: footer as never } }, [item({ status: 'z' }), item({ status: 'z' }), item({}), item({ status: 'y' })]); expect(['filled', 'empty', 'unique', 'percent_filled'].map((f) => (of(f) as { value: number }).value)).toEqual([3, 1, 2, 75]); expect(of('none')).toBeNull() })
  it('summarises status and numbers', () => { const s = summarize(status, [item({ status: 'z' }), item({ status: 'z' }), item({})]); expect(s).toMatchObject({ kind: 'battery', total: 3, parts: [{ id: 'z', count: 2 }, { id: NONE, count: 1 }] }); expect(summarize(col('number', { footer: 'max' }), [item({ number: 3 }), item({ number: 9 }), item({})])).toMatchObject({ value: 9 }) })
  it('builds stacked chart rows', () => { const d = chartData([item({ status: 'a', date: { date: '2026-01-05' }, number: 2 }), item({ status: 'z', date: { date: '2026-02-05' }, number: 3 })], { type: 'stacked_bar', x: 'date', y: 'number', agg: 'sum', stack: 'status' }, [status, col('date'), col('number')], names, []); expect(d.rows).toMatchObject([{ _key: '2026-01', a: 2, z: 0 }, { _key: '2026-02', a: 0, z: 3 }]) })
  it('spreads effort over working days and people', () => { const l = spread([{ id: 'x', people: ['u1', 'u2'], span: { start: '2026-01-02', end: '2026-01-05' }, effort: 8 }], '2026-01-01', '2026-01-31'); expect([...l.get('u1')!.keys()]).toEqual(['2026-01-02', '2026-01-05']); expect(l.get('u1')!.get('2026-01-02')!.total).toBe(2) })
})
describe('formula check', () => {
  const c = [{ key: 'hours', name: 'Hours' }, { key: 'plan', name: 'Planned dates' }], ok = (s: string) => checkFormula(s, c).ok
  it('accepts valid formulas', () => { for (const f of ['{hours} * 85', 'IF({hours} > 3, "big", "small")', '-(1 + 2) * ROUND({hours}, 1)', 'TODAY()', 'true', 'DAYS({plan#End}, {Planned dates#Start})']) expect(ok(f), f).toBe(true) })
  it('explains mistakes', () => { expect(checkFormula('{rate}', c)).toMatchObject({ message: 'There is no column called “rate”', at: 0 }); for (const f of ['', 'hours * 2', '1 +', 'SUM(1, 2', 'NOPE(1)', '1 2', '"open', '(1', '1)']) expect(ok(f), f).toBe(false) })
})
describe('map and mind map', () => {
  it('projects both ways and fits points', () => { const p = { lat: 52.52, lng: 13.405 }, q = project(p, 10), r = unproject(q.x, q.y, 10); expect(r.lat).toBeCloseTo(p.lat, 5); expect(r.lng).toBeCloseTo(p.lng, 5); expect(fit([p, { lat: 48.85, lng: 2.35 }], 800, 600).zoom).toBe(6); expect(tilesFor(p, 3, 512, 512).every((t) => /\/3\/\d\/\d\.png$/.test(t.url))).toBe(true); expect(parseLatLng('52.5, 13.4')).toEqual({ lat: 52.5, lng: 13.4 }); expect(parseLatLng('10 Main St, 90210')).toBeNull() })
  it('centres parents and hides collapsed branches', () => { const t = { id: 'r', label: 'r', children: [{ id: 'a', label: 'a', children: [{ id: 'a1', label: '', children: [] }] }, { id: 'b', label: 'b', children: [] }] }; expect(layout(t, new Set(), 100, 10).nodes.find((n) => n.node.id === 'r')!.y).toBe(5); expect(layout(t, new Set(['a'])).nodes).toHaveLength(3) })
})
describe('table rows', () => {
  const g = (id: string) => ({ id, board_id: 'b', name: id, color: '#111111', position: 0, collapsed: false })
  it('keeps every item reachable', () => { const s = sectionsOf([item({}, '1', { group_id: 'x' }), item({}, '2', { group_id: 'gone' })], [g('x'), g('y')], undefined, names); expect(s.map((x) => [x.key, x.items.length])).toEqual([['x', 1], ['y', 0], [NONE, 1]]) })
  it('lists an item under each of its people with distinct row keys', () => {
    const c = col('people'), s = sectionsOf([item({ people: [{ id: 'u1', kind: 'user' }, { id: 'u2', kind: 'user' }] })], [], c, names), r = flatten(s, { closed: new Set(), open: new Set(), subs: new Map(), canAdd: true, canAddSub: true })
    expect(r.filter((x) => x.t === 'item')).toHaveLength(2); expect(new Set(r.map((x) => x.key)).size).toBe(r.length)
  })
  it('shows open subitems and hides closed groups', () => { const s = sectionsOf([item({}, '1', { group_id: 'x' })], [g('x')], undefined, names), o = { open: new Set(['1']), subs: new Map([['1', [item({}, 's')]]]), canAdd: true, canAddSub: true }; expect(flatten(s, { ...o, closed: new Set() }).map((r) => r.t)).toEqual(['group', 'item', 'subhead', 'sub', 'addsub', 'add', 'foot', 'gap']); expect(flatten(s, { ...o, closed: new Set(['x']) }).map((r) => r.t)).toEqual(['group', 'foot', 'gap']) })
})
describe('local queries', () => {
  it('searches, sorts and keeps empty values last', () => { const n = col('number'), l = [item({ number: 5 }, '1', { name: 'Beta' }), item({}, '2', { name: 'Gamma' }), item({ number: 2 }, '3', { name: 'Alpha' }), item({}, '4', { name: 'Sub', parent_id: '1' })]; expect(queryLocal(l, { sort: [{ field: 'number', desc: true }] }, [n], names).map((i) => i.id)).toEqual(['1', '3', '2']); expect(queryLocal(l, { sort: [{ field: 'name', desc: false }] }, [n], names).map((i) => i.id)).toEqual(['3', '1', '2']); expect(queryLocal(l, { q: 'gam' }, [n], names).map((i) => i.id)).toEqual(['2']); expect(queryLocal(l, { parent_id: '1' }, [n], names)).toHaveLength(1) })
})
