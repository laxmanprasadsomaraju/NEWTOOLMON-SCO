/** Geometry for the day-based time axis shared by Timeline, Gantt and Workload. */
import { addDays, addMonths, dayNum, fmtDay, fromDayNum, isoWeek, quarter, startOfMonth, startOfWeek, today, weekday, type DateRange } from './dates'
import type { DepType } from './types'

export type Zoom = 'day' | 'week' | 'month' | 'quarter'
export const DAY_W: Record<Zoom, number> = { day: 40, week: 20, month: 7, quarter: 2.6 }
export type Axis = { from: number; days: number; dayWidth: number; zoom: Zoom }
/** Range that fits every span plus today, padded so there is always room to drag. */
export function axisFor(spans: DateRange[], zoom: Zoom, now = today(), weekStart = 1): Axis {
  const n = dayNum(now); let lo = n, hi = n; for (const s of spans) { lo = Math.min(lo, dayNum(s.start)); hi = Math.max(hi, dayNum(s.end)) }
  // One mistyped year must not create a million-pixel canvas.
  lo = Math.max(lo, n - 3650); hi = Math.min(hi, n + 3650)
  const pad = { day: 14, week: 28, month: 62, quarter: 185 }[zoom], a = fromDayNum(lo - pad), b = fromDayNum(hi + pad), fine = zoom === 'day' || zoom === 'week'
  const from = dayNum(fine ? startOfWeek(a, weekStart) : startOfMonth(a)), to = dayNum(fine ? addDays(startOfWeek(b, weekStart), 7) : addMonths(startOfMonth(b), 1))
  return { from, days: to - from, dayWidth: DAY_W[zoom], zoom }
}
export const xOf = (a: Axis, iso: string) => (dayNum(iso) - a.from) * a.dayWidth
export const dateAt = (a: Axis, x: number) => fromDayNum(a.from + Math.floor(x / a.dayWidth))
export const barOf = (a: Axis, r: DateRange) => { const x = xOf(a, r.start); return { x, w: Math.max(a.dayWidth, xOf(a, r.end) + a.dayWidth - x) } }
export const isWeekend = (iso: string) => { const d = weekday(iso); return d === 0 || d === 6 }
export type Tick = { x: number; w: number; label: string; key: string }
/** Two header rows: the coarse unit above, the fine one below. */
export function ticks(a: Axis, weekStart = 1): { major: Tick[]; minor: Tick[] } {
  const end = a.from + a.days, start = fromDayNum(a.from), jan = `${start.slice(0, 4)}-01-01`
  const walk = (first: string, next: (d: string) => string, label: (d: string) => string): Tick[] => { const out: Tick[] = []; for (let d = first; dayNum(d) < end; d = next(d)) { const s = Math.max(dayNum(d), a.from), e = Math.min(dayNum(next(d)), end); if (e > s) out.push({ key: d, x: (s - a.from) * a.dayWidth, w: (e - s) * a.dayWidth, label: label(d) }) } return out }
  const months = (f: Intl.DateTimeFormatOptions) => walk(startOfMonth(start), (d) => addMonths(d, 1), (d) => fmtDay(d, f)), years = () => walk(jan, (d) => addMonths(d, 12), (d) => d.slice(0, 4))
  if (a.zoom === 'day') return { major: months({ month: 'long', year: 'numeric' }), minor: walk(start, (d) => addDays(d, 1), (d) => fmtDay(d, { day: 'numeric' })) }
  if (a.zoom === 'week') return { major: months({ month: 'long', year: 'numeric' }), minor: walk(startOfWeek(start, weekStart), (d) => addDays(d, 7), (d) => `W${isoWeek(d)} · ${fmtDay(d, { day: 'numeric', month: 'short' })}`) }
  return a.zoom === 'month' ? { major: years(), minor: months({ month: 'long' }) } : { major: years(), minor: walk(jan, (d) => addMonths(d, 3), (d) => `Q${quarter(d)}`) }
}

export type Box = { x: number; w: number; y: number }
/** Dragging from one bar's end to another's: the two ends decide the dependency type. */
export const depType = (from: 'start' | 'end', to: 'start' | 'end'): DepType => (from === 'end' ? (to === 'start' ? 'FS' : 'FF') : to === 'start' ? 'SS' : 'SF')
/** Right-angled connector between the ends a dependency type joins. `y` is each bar's vertical centre. */
export function depPath(a: Box, b: Box, type: DepType, rowH: number, stub = 10): string {
  const out = type === 'FS' || type === 'FF', into = type === 'FS' || type === 'SF', x1 = out ? a.x + a.w : a.x, x2 = into ? b.x : b.x + b.w, d1 = out ? 1 : -1, p = x1 + d1 * stub, q = x2 + (into ? -stub : stub)
  if (type === 'FF' || type === 'SS') { const m = type === 'FF' ? Math.max(p, q) : Math.min(p, q); return `M${x1} ${a.y}H${m}V${b.y}H${x2}` }
  if (d1 * (q - p) >= 0) return `M${x1} ${a.y}H${p}V${b.y}H${x2}`
  const mid = a.y + (b.y >= a.y ? 1 : -1) * (rowH / 2); return `M${x1} ${a.y}H${p}V${mid}H${q}V${b.y}H${x2}`
}
export const arrowHead = (b: Box, type: DepType) => { const into = type === 'FS' || type === 'SF'; return `M${into ? b.x : b.x + b.w} ${b.y}l${into ? -5 : 5} -3.5v7z` }
/** Would adding `from → to` close a loop? Edges run predecessor → successor. */
export function makesCycle(edges: { from: string; to: string }[], from: string, to: string): boolean {
  const next = new Map<string, string[]>(); for (const e of edges) { const l = next.get(e.from); if (l) l.push(e.to); else next.set(e.from, [e.to]) }
  const seen = new Set<string>(), stack = [to]; while (stack.length) { const n = stack.pop()!; if (n === from) return true; if (!seen.has(n)) { seen.add(n); stack.push(...(next.get(n) ?? [])) } } return false
}
