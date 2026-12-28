/** Planner geometry: everything here is in whole days from the first visible day. */
import { addDays, differenceInCalendarDays, format, parseISO } from 'date-fns'
import { iso } from './format'
export type Span = { start_date: string; end_date: string }
export const dayIndex = (from: string, d: string) => differenceInCalendarDays(parseISO(d), parseISO(from))
export const shift = (d: string, by: number) => iso(addDays(parseISO(d), by))
export const dayList = (from: string, n: number) => Array.from({ length: n }, (_, i) => shift(from, i))
/** Visible part of a span, or null when it lies outside. */
export function place(s: Span, from: string, days: number): { at: number; len: number; startsBefore: boolean; endsAfter: boolean } | null {
  const a = dayIndex(from, s.start_date), b = dayIndex(from, s.end_date); if (b < 0 || a >= days || b < a) return null
  const at = Math.max(0, a); return { at, len: Math.min(days - 1, b) - at + 1, startsBefore: a < 0, endsAfter: b >= days }
}
/** Assigns overlapping spans to rows, earliest first, so bars never cover each other. */
export function lanes<T extends Span>(spans: T[]): { item: T; lane: number }[] {
  const ends: string[] = []
  return [...spans].sort((a, b) => a.start_date.localeCompare(b.start_date) || b.end_date.localeCompare(a.end_date)).map((item) => {
    let lane = ends.findIndex((e) => e < item.start_date); if (lane < 0) lane = ends.length
    ends[lane] = item.end_date; return { item, lane }
  })
}
export type DragMode = 'move' | 'start' | 'end'
/** Result of dragging a bar by whole days. An edge can't cross the other edge. */
export function dragSpan(s: Span, mode: DragMode, by: number): Span {
  if (mode === 'move') return { start_date: shift(s.start_date, by), end_date: shift(s.end_date, by) }
  if (mode === 'start') { const n = shift(s.start_date, by); return { start_date: n > s.end_date ? s.end_date : n, end_date: s.end_date } }
  const n = shift(s.end_date, by); return { start_date: s.start_date, end_date: n < s.start_date ? s.start_date : n }
}
export const spanOf = (a: string, b: string): Span => (a <= b ? { start_date: a, end_date: b } : { start_date: b, end_date: a })
/** ISO weekday 1–7, as orgs.workdays stores it. */
export const isWorkday = (d: string, workdays: number[]) => workdays.includes(parseISO(d).getDay() || 7)
export const workdaysIn = (s: Span, workdays: number[]) => dayList(s.start_date, dayIndex(s.start_date, s.end_date) + 1).filter((d) => isWorkday(d, workdays)).length

export type DayLoad = { capacity: number; booked: number; tentative: number; tasks: number; /** Firm bookings on work clients pay for, and how much of that is meant to be there. */ billable?: number; target?: number | null; time_off?: number | boolean | string | null }
export type Load = 'off' | 'free' | 'some' | 'full' | 'over'
/** Tasks and bookings describe the same hours from two sides, so the larger one counts, not their sum. */
export const loadOf = (d?: DayLoad): number => (d ? Math.max(d.booked, d.tasks ?? 0) : 0)
export function heat(d?: DayLoad): Load { if (!d) return 'off'; const used = loadOf(d); if (d.capacity <= 0) return used > 0 ? 'over' : 'off'; const r = used / d.capacity; return r > 1.001 ? 'over' : r >= 0.8 ? 'full' : r > 0 ? 'some' : 'free' }
/** How a booking was put: hours a day, a share of the day, or hours in all. */
export type Measure = 'hours' | 'share' | 'total'
export const amountOf = (b: Record<string, unknown>): string => { const n = (v: unknown) => String(Math.round(Number(v ?? 0) * 10) / 10); return b.measure === 'share' ? `${n(b.share)} %` : b.measure === 'total' ? `${n(b.total_hours)} h in all` : `${n(b.hours_per_day)} h` }
export type Show = 'share' | 'hours' | 'free'
/** What a cell says: how full it is, how many hours that is, or how many are left. */
export function said(l: DayLoad, show: Show): string { const used = loadOf(l), n = (v: number) => String(Math.round(v * 10) / 10); if (show === 'hours') return n(used); if (show === 'free') return n(l.capacity - used); return l.capacity > 0 ? `${Math.round((used / l.capacity) * 100)}%` : '' }
export type Sure = 'all' | 'firm' | 'tentative'
/** Load with only the bookings asked for: tentative ones as if they were certain, or not at all. */
export const asked = (days: Record<string, DayLoad>, sure: Sure): Record<string, DayLoad> => (sure === 'firm' ? days : Object.fromEntries(Object.entries(days).map(([d, l]) => [d, sure === 'tentative' ? { ...l, booked: l.tentative, tasks: 0 } : { ...l, booked: l.booked + l.tentative }])))
type Booked = Record<string, unknown> & { days?: Record<string, number>; tentative?: boolean }
/** The load of a few bookings by themselves, as for one project or a role. */
export function loadOfAll(list: Booked[], sure: Sure, days: string[]): Record<string, DayLoad> {
  const out: Record<string, DayLoad> = Object.fromEntries(days.map((d) => [d, { capacity: 0, booked: 0, tentative: 0, tasks: 0 }]))
  for (const b of list) for (const [d, h] of Object.entries(b.days ?? {})) { const x = out[d]; if (x && (sure === 'all' || !!b.tentative === (sure === 'tentative'))) x.booked += h } return out
}
export type Bucket = { from: string; to: string; label: string; sub: string; days: string[] }
/** Day or week columns over the visible range. */
export function buckets(from: string, days: number, by: 'day' | 'week'): Bucket[] {
  const all = dayList(from, days); if (by === 'day') return all.map((d) => ({ from: d, to: d, label: format(parseISO(d), 'EEEEE'), sub: format(parseISO(d), 'd'), days: [d] }))
  const out: Bucket[] = []; for (let i = 0; i < all.length; i += 7) { const w = all.slice(i, i + 7); out.push({ from: w[0]!, to: w.at(-1)!, label: format(parseISO(w[0]!), 'd MMM'), sub: `W${format(parseISO(w[0]!), 'I')}`, days: w }) } return out
}
export function sumLoad(days: Record<string, DayLoad>, list: string[]): DayLoad { return list.reduce<DayLoad>((a, d) => { const x = days[d]; return x ? { capacity: a.capacity + x.capacity, booked: a.booked + x.booked, tentative: a.tentative + x.tentative, tasks: a.tasks + (x.tasks ?? 0), billable: (a.billable ?? 0) + (x.billable ?? 0), target: x.target == null ? a.target : (a.target ?? 0) + x.target } : a }, { capacity: 0, booked: 0, tentative: 0, tasks: 0 }) }
/** People with at least `hours` a day free (tentative work counts as taken) on enough days between two dates, best match first. */
export function availability<P extends { days: Record<string, DayLoad> }>(people: P[], span: Span, perDay: number): { person: P; free: number; daysFree: number; workdays: number }[] {
  const list = dayList(span.start_date, dayIndex(span.start_date, span.end_date) + 1)
  return people.map((person) => { let free = 0, daysFree = 0, workdays = 0; for (const d of list) { const x = person.days[d]; if (!x || x.capacity <= 0) continue; workdays++; const f = Math.max(0, x.capacity - loadOf(x) - x.tentative); free += f; if (f + 1e-6 >= perDay) daysFree++ } return { person, free, daysFree, workdays } }).filter((r) => r.daysFree > 0).sort((a, b) => b.daysFree - a.daysFree || b.free - a.free)
}
