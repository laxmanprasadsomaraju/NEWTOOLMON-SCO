import { describe, expect, it } from 'vitest'
import { blankLine, dropLine, edit, moveLine, nextSection, parseNum, roleRate, round2, sections, toPayload, totals } from './billing'
import { editable, lifecycle, nextActions, type Ctx } from './documents'
import { parseDuration } from './format'
import { between, forecast, stageSummary } from './pipeline'
import { amountOf, asked, availability, buckets, dragSpan, heat, lanes, loadOfAll, place, said, workdaysIn } from './planner'
import { dayIn, findRows, groupRows, lacking, mergeRows, planEdit, rounded, rowsOnly, weekDays, weekOf, type GridRow } from './timesheet'

const line = (quantity: number, unit_price: number, discount_pct = 0, tax_rate = 0) => blankLine({ quantity, unit_price, discount_pct, tax_rate })
describe('document totals match the server (cases from money.rs)', () => {
  it('rounds half away from zero', () => { for (const [i, o] of [[1.005, 1.01], [-1.005, -1.01], [2.675, 2.68], [0.004999, 0], [-0.005, -0.01]]) expect(round2(i!)).toBeCloseTo(o!, 10) })
  it('applies line discount, document discount, then tax per line', () => {
    const t = totals([line(3, 33.335, 10, 19), line(1, 0.05, 0, 10)], 5)
    expect(t.lines.map((l) => [l.amount, l.net, l.tax])).toEqual([[90, 85.5, 16.25], [0.05, 0.05, 0.01]]); expect([t.subtotal, t.tax_total, t.total]).toEqual([85.55, 16.26, 101.81])
  })
  it('rounds tax per line, not on the sum', () => expect(totals([line(1, 0.33, 0, 20), line(1, 0.33, 0, 20), line(1, 0.33, 0, 20)], 0).tax_total).toBe(0.21))
  it('counts optional lines only once selected', () => {
    const t = totals([{ ...line(1, 100), optional: true, selected: false }, { ...line(2, 50), optional: true }, { ...line(1, 10), selected: false, hours: 2 }], 0)
    expect([t.total, t.hours, t.lines[0]!.amount, t.optional_total]).toEqual([110, 2, 100, 100])
  })
  it('leaves deductions out of the document discount', () => { const t = totals([line(1, 1000, 0, 20), line(1, -300, 0, 20)], 10); expect([t.subtotal, t.tax_total]).toEqual([600, 120]) })
  it('reports margin, and none on a zero subtotal', () => { expect(totals([{ ...line(2, 100), unit_cost: 60 }], 0)).toMatchObject({ margin: 80, margin_pct: 40 }); expect(totals([], 0).margin_pct).toBeNull() })
})
describe('line editing', () => {
  it('keeps hours in step with quantity for hourly lines only', () => { const l = blankLine({ unit: 'h', quantity: 2, hours: 2 }); expect(edit(l, { quantity: 5 }).hours).toBe(5); expect(edit(l, { unit: 'pc' }).hours).toBe(0); expect(edit(blankLine({ hours: 3 }), { quantity: 5 }).hours).toBe(3) })
  it('leaves hours alone once set apart', () => expect(edit(blankLine({ unit: 'h', quantity: 2, hours: 5 }), { quantity: 3 }).hours).toBe(5))
  it('reads amounts in either notation', () => { for (const [t, n] of [['1,234.50', 1234.5], ['1.234,50', 1234.5], ['12,5', 12.5], ['-3', -3], ['', 0], ['1,000,000', 1e6], ['x', null], ['1.', 1]] as const) expect(parseNum(t)).toBe(n) })
  it('crosses a section boundary before swapping', () => {
    const l = [blankLine({ name: 'a', section: 'X' }), blankLine({ name: 'b', section: 'Y' })]; const m = moveLine(l, 1, -1)
    expect(m.map((x) => [x.name, x.section])).toEqual([['a', 'X'], ['b', 'X']]); expect(moveLine(m, 1, -1).map((x) => x.name)).toEqual(['b', 'a']); expect(moveLine(l, 0, -1)[0]!.section).toBeNull()
  })
  it('drops into the target section and names new sections uniquely', () => { const l = [blankLine({ name: 'a' }), blankLine({ name: 'b', section: 'Section 1' })]; expect(dropLine(l, 0, 1).map((x) => [x.name, x.section])).toEqual([['b', 'Section 1'], ['a', 'Section 1']]); expect(nextSection(l)).toBe('Section 2'); expect(sections(l)).toHaveLength(2) })
  it('does not send untouched blank rows', () => expect(toPayload([blankLine(), blankLine({ name: 'x' })])).toEqual([expect.objectContaining({ name: 'x', position: 1 })]))
  it('prefers the client rate card, then the default, then the role, converting currency', () => {
    const cards = [{ id: 'd', company_id: null, is_default: true, currency: null }, { id: 'c', company_id: 'acme', is_default: false, currency: 'EUR' }], rates = [{ rate_card_id: 'd', job_role_id: 'r', user_id: null, work_type_id: null, hourly: 100 }, { rate_card_id: 'c', job_role_id: 'r', user_id: null, work_type_id: null, hourly: 80 }]
    expect(roleRate({ id: 'r', bill_rate: 50 }, cards, rates, 'acme', 'EUR', 'USD', 1.25)).toBe(80); expect(roleRate({ id: 'r', bill_rate: 50 }, cards, rates, null, 'EUR', 'USD', 1.25)).toBe(80); expect(roleRate({ id: 'z', bill_rate: 50 }, cards, rates, 'acme', 'USD', 'USD', 1)).toBe(50)
  })
})
describe('document lifecycle', () => {
  const c = (kind: string, status: string, p: Partial<Ctx> = {}) => nextActions({ kind, status, balance: 100, paid: 0, hasProject: false, canWrite: true, canProject: true, canApprove: false, hasLines: true, numbered: false, derived: false, ...p })
  it('offers only valid steps', () => {
    expect(c('quote', 'draft')).toEqual(['send', 'request-approval', 'duplicate', 'delete']); expect(c('quote', 'draft', { hasLines: false })).toEqual(['duplicate', 'delete'])
    expect(c('quote', 'accepted')).toEqual(['convert', 'create-project', 'close', 'duplicate', 'void']); expect(c('quote', 'accepted', { hasProject: true })).not.toContain('create-project')
    expect(c('quote', 'sent')).not.toContain('remind'); expect(c('quote', 'sent', { derived: true })).not.toContain('reopen')
    expect(c('invoice', 'sent')[0]).toBe('payment'); expect(c('invoice', 'sent')).not.toContain('reopen'); expect(c('invoice', 'partially_paid', { paid: 10 })).not.toContain('void'); expect(c('invoice', 'paid')).toEqual(['credit', 'duplicate'])
    expect(c('invoice', 'draft', { numbered: true })).toContain('void'); expect(c('purchase_order', 'sent')).toEqual(expect.arrayContaining(['mark-received', 'convert'])); expect(c('bill', 'draft')[0]).toBe('mark-received'); expect(c('quote', 'void')).toEqual(['duplicate'])
  })
  it('lets a read-only approver decide', () => expect(c('quote', 'pending_approval', { canWrite: false, canApprove: true })).toEqual(['approve', 'reject']))
  it('tracks progress', () => { expect(lifecycle('invoice', 'overdue')).toEqual({ steps: ['draft', 'sent', 'paid'], at: 1 }); expect(lifecycle('quote', 'declined').steps).toEqual(['draft', 'sent', 'declined']); expect(editable('sent')).toBe(false) })
})
describe('planner', () => {
  it('says how a booking was put and how full a cell is', () => {
    expect([amountOf({ measure: 'share', share: '50.00' }), amountOf({ measure: 'total', total_hours: 22.5 }), amountOf({ hours_per_day: '6' })]).toEqual(['50 %', '22.5 h in all', '6 h'])
    const l = { capacity: 8, booked: 6, tentative: 2, tasks: 0 }; expect([said(l, 'share'), said(l, 'hours'), said(l, 'free')]).toEqual(['75%', '6', '2'])
    expect(asked({ a: l }, 'all').a!.booked).toBe(8); expect(asked({ a: l }, 'tentative').a!.booked).toBe(2)
    const both: { days: Record<string, number>; tentative?: boolean }[] = [{ days: { a: 4, z: 1 } }, { days: { a: 2 }, tentative: true }]; expect([loadOfAll(both, 'all', ['a']).a!.booked, loadOfAll(both, 'firm', ['a']).a!.booked, loadOfAll(both, 'tentative', ['a']).a!.booked]).toEqual([6, 4, 2])
  })
  const s = (start_date: string, end_date: string) => ({ start_date, end_date })
  it('clips spans to the visible range', () => { expect(place(s('2026-01-01', '2026-01-10'), '2026-01-05', 3)).toEqual({ at: 0, len: 3, startsBefore: true, endsAfter: true }); expect(place(s('2026-01-01', '2026-01-04'), '2026-01-05', 3)).toBeNull() })
  it('stacks overlaps into lanes and reuses free ones', () => expect(lanes([s('2026-01-01', '2026-01-03'), s('2026-01-03', '2026-01-05'), s('2026-01-04', '2026-01-06')]).map((x) => x.lane)).toEqual([0, 1, 0]))
  it('moves and resizes without inverting, across DST and month ends', () => { expect(dragSpan(s('2026-03-27', '2026-03-30'), 'move', 4)).toEqual(s('2026-03-31', '2026-04-03')); expect(dragSpan(s('2026-01-01', '2026-01-03'), 'start', 9)).toEqual(s('2026-01-03', '2026-01-03')); expect(dragSpan(s('2026-01-01', '2026-01-03'), 'end', -9)).toEqual(s('2026-01-01', '2026-01-01')) })
  it('counts workdays and buckets weeks', () => { expect(workdaysIn(s('2026-01-01', '2026-01-07'), [1, 2, 3, 4, 5])).toBe(5); expect(buckets('2026-01-05', 14, 'week').map((b) => b.days.length)).toEqual([7, 7]) })
  it('grades load and never double-counts tasks', () => { const d = (capacity: number, booked: number, tasks = 0) => ({ capacity, booked, tasks, tentative: 0 }); expect([heat(d(8, 0)), heat(d(8, 4, 4)), heat(d(8, 8)), heat(d(8, 9)), heat(d(0, 0)), heat(d(0, 2))]).toEqual(['free', 'some', 'full', 'over', 'off', 'over']) })
  it('finds who is free, best first', () => { const p = (id: string, booked: number) => ({ id, days: { '2026-01-05': { capacity: 8, booked, tentative: 0, tasks: 0 }, '2026-01-06': { capacity: 8, booked: 0, tentative: 6, tasks: 0 } } }); expect(availability([p('busy', 8), p('free', 0)], s('2026-01-05', '2026-01-06'), 4).map((r) => [r.person.id, r.daysFree])).toEqual([['free', 1]]) })
})
describe('timesheet', () => {
  const g = (id: string, m = 0): GridRow => ({ item: null, project: { id, name: id }, work_type: null, days: m ? { d: { minutes: m, entry_ids: ['e'] } } : {} })
  it('finds the week start', () => { expect(weekOf('2026-01-01', 1)).toBe('2025-12-29'); expect(weekOf('2026-01-04', 7)).toBe('2026-01-04'); expect(weekOf('2026-01-04', 1)).toBe('2025-12-29'); expect(weekDays('2025-12-29').at(-1)).toBe('2026-01-04') })
  it('turns a typed total into one write', () => {
    expect(planEdit(undefined, 60)).toEqual({ do: 'create', minutes: 60 }); expect(planEdit({ minutes: 60, entry_ids: ['a'] }, 90)).toEqual({ do: 'update', id: 'a', minutes: 90 }); expect(planEdit({ minutes: 60, entry_ids: ['a'] }, 0)).toEqual({ do: 'delete', id: 'a' })
    expect(planEdit({ minutes: 60, entry_ids: ['a', 'b'] }, 90)).toEqual({ do: 'create', minutes: 30 }); expect(planEdit({ minutes: 60, entry_ids: ['a', 'b'] }, 30)).toBeNull(); expect(planEdit({ minutes: 60, entry_ids: ['a'] }, 60)).toEqual({ do: 'none' })
  })
  it('copies rows without hours and never duplicates a row', () => { expect(rowsOnly([g('a', 5), g('b')])).toEqual([g('a')]); expect(mergeRows([g('a', 5)], [g('a'), g('b')])).toHaveLength(2) })
  it('groups rows by what they belong to, tasks before loose work, and leaves the rest for last', () => {
    const r = (item: string | null, project: string | null, client: string | null): GridRow => ({ item: item ? { id: item, name: item } : null, project: project ? { id: project, name: project } : null, client: client ? { id: client, name: client } : null, work_type: null, days: {} })
    const rows = [r('x', null, null), r(null, 'P', 'C'), r('a', 'P', 'C'), r('b', 'Q', 'C')]
    expect(groupRows(rows, 'project').map((g) => [g.name, g.hint, g.rows.map((x) => x.item?.id ?? '-')])).toEqual([['P', 'C', ['a', '-']], ['Q', 'C', ['b']], ['No project', undefined, ['x']]])
    expect(groupRows(rows, 'client').map((g) => g.name)).toEqual(['C', 'No client']); expect(groupRows(rows, 'none')[0]!.rows).toBe(rows)
    expect(findRows(rows, { q: 'p a' }).map((x) => x.item?.id)).toEqual(['a']); expect(findRows(rows, { client: 'C', project: 'Q' })).toHaveLength(1)
  })
  it('says what the server will round to', () => {
    const p = { round_to: 15, round_how: 'nearest' as const, min_minutes: 0 }; expect([1, 7, 8, 22, 23, 60].map((m) => rounded(p, m))).toEqual([15, 15, 15, 15, 30, 60]); expect(rounded({ ...p, round_how: 'up' }, 61)).toBe(75); expect(rounded({ ...p, round_how: 'down' }, 14)).toBe(15); expect(rounded({ round_to: 1, round_how: 'nearest', min_minutes: 30 }, 5)).toBe(30); expect(rounded(p, 0)).toBe(0)
    expect(lacking({ require: ['note', 'item'] }, { note: '', item: 'a' })).toEqual(['note'])
  })
  it('reads durations', () => { for (const [t, m] of [['1:30', 90], ['1.5', 90], ['1h30m', 90], ['1h 30m', 90], ['90m', 90], ['1,5', 90], ['', 0], ['.5', 30]] as const) expect(parseDuration(t)).toBe(m); expect(parseDuration('abc')).toBeNull(); expect(parseDuration('1:75')).toBeNull() })
})
describe('pipeline', () => {
  const st = [{ id: 'o', probability: 50, kind: 'open' }, { id: 'w', kind: 'won' }, { id: 'l', kind: 'lost' }]
  it('sums and weights by deal probability first', () => expect(stageSummary([{ id: '1', stage_id: 'o', value: 100 }, { id: '2', stage_id: 'o', value: 100, probability: 10 }], st[0]!)).toMatchObject({ count: 2, sum: 200, weighted: 60 }))
  it('positions between neighbours', () => { expect(between(1, 2)).toBe(1.5); expect(between(null, 2)).toBe(1); expect(between(2)).toBe(3); expect(between()).toBe(1) })
  it('forecasts by month, undated last, lost left out', () => expect(forecast([{ id: '1', stage_id: 'o', value: 100, expected_close: '2026-02-03' }, { id: '2', stage_id: 'w', value: 50, closed_at: '2026-01-09T00:00:00Z' }, { id: '3', stage_id: 'l', value: 9 }, { id: '4', stage_id: 'o', value: 10 }], st)).toMatchObject([{ month: '2026-01', won: 50 }, { month: '2026-02', open: 100, weighted: 50 }, { month: '' }]))
})

describe('the day somewhere else', () => { it('is another one around midnight', () => { const at = new Date('2026-12-27T23:30:00Z'); expect(dayIn('Europe/Berlin', at)).toBe('2026-12-28'); expect(dayIn('UTC', at)).toBe('2026-12-27'); expect(dayIn('Pacific/Pago_Pago', at)).toBe('2026-12-27') }) })
