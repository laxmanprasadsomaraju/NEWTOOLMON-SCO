/** Calendar-day maths on `YYYY-MM-DD` strings. Day numbers are UTC so daylight saving can never shift a bar. */
export type DateRange = { start: string; end: string }
export const dayNum = (iso: string) => Math.round(Date.UTC(+iso.slice(0, 4), +iso.slice(5, 7) - 1, +iso.slice(8, 10)) / 86_400_000)
export const fromDayNum = (n: number) => new Date(n * 86_400_000).toISOString().slice(0, 10)
export const addDays = (iso: string, n: number) => fromDayNum(dayNum(iso) + n)
export const diffDays = (a: string, b: string) => dayNum(b) - dayNum(a)
export const today = () => { const d = new Date(); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}` }
/** 0 = Sunday … 6 = Saturday. */
export const weekday = (iso: string) => (((dayNum(iso) + 4) % 7) + 7) % 7
export const startOfWeek = (iso: string, weekStart = 1) => addDays(iso, -((weekday(iso) - weekStart + 7) % 7))
export const startOfMonth = (iso: string) => `${iso.slice(0, 7)}-01`
export function addMonths(iso: string, n: number) {
  const m = +iso.slice(0, 4) * 12 + +iso.slice(5, 7) - 1 + n, y = Math.floor(m / 12), mm = (m % 12) + 1
  const last = new Date(Date.UTC(y, mm, 0)).getUTCDate()
  return `${String(y).padStart(4, '0')}-${String(mm).padStart(2, '0')}-${String(Math.min(+iso.slice(8, 10), last)).padStart(2, '0')}`
}
export const isIso = (s: unknown): s is string => typeof s === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(s) && fromDayNum(dayNum(s)) === s
/** Six-or-fewer whole weeks covering a month. */
export function monthGrid(month: string, weekStart = 1): string[][] {
  const first = startOfWeek(startOfMonth(month), weekStart), next = addMonths(startOfMonth(month), 1), weeks: string[][] = []
  for (let d = first; dayNum(d) < dayNum(next); d = addDays(d, 7)) weeks.push(Array.from({ length: 7 }, (_, i) => addDays(d, i)))
  return weeks
}
export function isoWeek(iso: string) {
  const thu = addDays(startOfWeek(iso, 1), 3)
  return Math.floor(diffDays(`${thu.slice(0, 4)}-01-01`, thu) / 7) + 1
}
export const quarter = (iso: string) => Math.floor((+iso.slice(5, 7) - 1) / 3) + 1
const fmtCache = new Map<string, Intl.DateTimeFormat>()
export function fmtDay(iso: string, opts: Intl.DateTimeFormatOptions) {
  const k = JSON.stringify(opts); let f = fmtCache.get(k)
  if (!f) fmtCache.set(k, (f = new Intl.DateTimeFormat('en-GB', { ...opts, timeZone: 'UTC' })))
  return f.format(new Date(dayNum(iso) * 86_400_000)).replace('Sept ', 'Sep ') // the rest of the app writes 5 Sep 2026
}
/** Buckets a date for charts and grouping; the key sorts chronologically. */
export function bucket(iso: string, by: 'day' | 'week' | 'month' | 'quarter'): { key: string; label: string } {
  if (by === 'week') { const s = startOfWeek(iso); return { key: s, label: fmtDay(s, { day: 'numeric', month: 'short' }) } }
  if (by === 'month') return { key: iso.slice(0, 7), label: fmtDay(`${iso.slice(0, 7)}-01`, { month: 'short', year: '2-digit' }) }
  if (by === 'quarter') return { key: `${iso.slice(0, 4)}-Q${quarter(iso)}`, label: `Q${quarter(iso)} ${iso.slice(0, 4)}` }
  return { key: iso, label: fmtDay(iso, { day: 'numeric', month: 'short' }) }
}
const MONTHS = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec']
const make = (y: number, m: number, d: number) => { const s = `${String(y).padStart(4, '0')}-${String(m).padStart(2, '0')}-${String(d).padStart(2, '0')}`; return isIso(s) ? s : null }
/** Reads what people type or paste: ISO, "3 Mar 2026", "Mar 3", "today", "+3d", and numeric dates in the browser's own order. */
export function parseDate(text: string, now = today(), dayFirst = localeDayFirst()): string | null {
  const t = text.trim().toLowerCase().replace(/,/g, ' ').replace(/\s+/g, ' '); if (!t) return null
  let m = t.match(/^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})(?:[t ].*)?$/); if (m) return make(+m[1]!, +m[2]!, +m[3]!)
  if (t === 'today') return now
  if (t === 'tomorrow') return addDays(now, 1)
  if (t === 'yesterday') return addDays(now, -1)
  m = t.match(/^\+(\d{1,4})\s*([dwm])?$/); if (m) return m[2] === 'm' ? addMonths(now, +m[1]!) : addDays(now, +m[1]! * (m[2] === 'w' ? 7 : 1))
  const year = (s?: string) => (s ? (s.length === 2 ? 2000 + +s : +s) : +now.slice(0, 4)), month = (s: string) => MONTHS.indexOf(s.slice(0, 3)) + 1
  m = t.match(/^(\d{1,2})(?:st|nd|rd|th)? ([a-z]{3,9})\.?(?: (\d{4}|\d{2}))?$/); if (m && month(m[2]!)) return make(year(m[3]), month(m[2]!), +m[1]!)
  m = t.match(/^([a-z]{3,9})\.? (\d{1,2})(?:st|nd|rd|th)?(?: (\d{4}))?$/); if (m && month(m[1]!)) return make(year(m[3]), month(m[1]!), +m[2]!)
  m = t.match(/^(\d{1,2})[-/.](\d{1,2})(?:[-/.](\d{4}|\d{2}))?$/)
  if (m) { const a = +m[1]!, b = +m[2]!, df = a > 12 ? true : b > 12 ? false : t.includes('.') ? true : dayFirst; return make(year(m[3]), df ? b : a, df ? a : b) }
  return null
}
function localeDayFirst() { const p = new Intl.DateTimeFormat(undefined).formatToParts(new Date(2026, 0, 31)); return p.findIndex((x) => x.type === 'day') < p.findIndex((x) => x.type === 'month') }
export function parseTime(text: string): string | null {
  const m = text.trim().toLowerCase().match(/^(\d{1,2})(?:[:.](\d{2}))?\s*(am|pm|a|p)?$/); if (!m) return null
  let h = +m[1]!; const min = +(m[2] ?? 0), ap = m[3]?.[0]
  if (ap) { if (h < 1 || h > 12) return null; h = (h % 12) + (ap === 'p' ? 12 : 0) }
  return h < 24 && min < 60 ? `${String(h).padStart(2, '0')}:${String(min).padStart(2, '0')}` : null
}
export type Lane<T> = { item: T; lane: number; from: number; to: number }
/** Packs overlapping spans into the fewest lanes. Longer spans go first within a day so bars line up across a week. */
export function packLanes<T extends DateRange>(items: T[]): { lanes: Lane<T>[]; count: number } {
  const ends: number[] = [], lanes: Lane<T>[] = []
  for (const item of [...items].sort((a, b) => dayNum(a.start) - dayNum(b.start) || dayNum(b.end) - dayNum(a.end))) {
    const from = dayNum(item.start), to = Math.max(from, dayNum(item.end)); let lane = ends.findIndex((e) => e < from); if (lane < 0) lane = ends.length
    ends[lane] = to; lanes.push({ item, lane, from, to })
  }
  return { lanes, count: ends.length }
}
/** The new range after dragging a bar (or one of its ends) by `delta` days. An end can meet the other end but never cross it. */
export function dragRange(r: DateRange, mode: 'move' | 'start' | 'end', delta: number): DateRange {
  if (mode === 'move') return { start: addDays(r.start, delta), end: addDays(r.end, delta) }
  const s = dayNum(r.start), e = dayNum(r.end)
  return mode === 'start' ? { start: fromDayNum(Math.min(s + delta, e)), end: r.end } : { start: r.start, end: fromDayNum(Math.max(e + delta, s)) }
}
