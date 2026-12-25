/** Calendar geometry. A place in time is a date and minutes since midnight on a wall clock in one time zone. */
import { dayIndex, shift } from './planner'

export type Spot = { date: string; min: number }
export type Block = { id: string; kind: string; title: string; user_id?: string; user_ids?: string[]; row_id?: string; start?: string | null; end?: string | null; all_day?: boolean; untimed?: boolean; date?: string; start_date?: string; end_date?: string; color?: string | null; tentative?: boolean; editable?: boolean; logged?: boolean; private?: boolean; origin?: string | null; suggestion?: Suggestion; note?: string | null; url?: string | null; minutes?: number; hours_per_day?: number; half_day?: boolean; free?: boolean; [k: string]: unknown }
export type Suggestion = { origin: string; kind: string; title: string; note?: string | null; date: string; start?: string | null; end?: string | null; minutes: number; billable?: boolean | null; project_id?: string | null; project_name?: string | null; item_id?: string | null; item_name?: string | null; work_type_id?: string | null; why?: string | null }
export type Day = { user_id: string; date: string; contract: number; expected: number; holiday: string | null; off: boolean; day_start: string; minutes?: number }
export type Person = { id: string; name: string; color: string | null; avatar_url: string | null; timezone: string | null }
export type Calendar = { from: string; to: string; timezone: string; people: Person[]; days: Day[]; blocks: Block[] }

const formats = new Map<string, Intl.DateTimeFormat>()
function clock(tz: string) { let f = formats.get(tz); if (!f) formats.set(tz, f = new Intl.DateTimeFormat('en-US', { timeZone: tz, hourCycle: 'h23', year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' })); return f }
/** What the clock on the wall says there at this instant. */
export function spot(at: string | Date | number, tz: string): Spot { const p: Record<string, string> = {}; for (const x of clock(tz).formatToParts(new Date(at))) p[x.type] = x.value; return { date: `${p.year}-${p.month}-${p.day}`, min: +p.hour! * 60 + +p.minute! } }
/** The instant a wall clock shows this. A time that spring skips moves on by the hour it skipped; one that comes twice in autumn is the first. */
export function instant(s: Spot, tz: string): Date {
  const wall = Date.parse(`${s.date}T00:00:00Z`) + s.min * 60_000; const off = (t: number) => { const c = spot(t, tz); return Date.parse(`${c.date}T00:00:00Z`) + c.min * 60_000 - t }
  const a = wall - off(wall - 86_400_000), b = wall - off(wall + 86_400_000); const fits = [a, b].filter((t) => t + off(t) === wall); return new Date(fits.length ? Math.min(...fits) : a)
}
export const SNAP = 15
export const snap = (min: number, by = SNAP) => Math.round(min / by) * by
/** Minutes from the start of `from`, so a span may run past midnight. */
export const absolute = (s: Spot, from: string) => dayIndex(from, s.date) * 1440 + s.min
export const relative = (abs: number, from: string): Spot => { const d = Math.floor(abs / 1440); return { date: shift(from, d), min: abs - d * 1440 } }
export const hhmm = (min: number) => `${String(Math.floor(min / 60) % 24).padStart(2, '0')}:${String(min % 60).padStart(2, '0')}`
export const minutesOf = (t: string) => { const [h, m] = t.split(':'); return +h! * 60 + +(m ?? 0) }
/** A clock time as people here write it. */
export const time = (at: string | Date, tz: string) => new Intl.DateTimeFormat(undefined, { timeZone: tz, hour: '2-digit', minute: '2-digit' }).format(new Date(at))
export const zoneName = (tz: string, at = new Date()) => new Intl.DateTimeFormat('en-GB', { timeZone: tz, timeZoneName: 'shortOffset' }).formatToParts(at).find((p) => p.type === 'timeZoneName')?.value ?? tz
export const isAllDay = (b: Block) => !!(b.all_day || b.untimed || !b.start || !b.end)
export const days = (b: Block): { start_date: string; end_date: string } => ({ start_date: b.start_date ?? b.date ?? '', end_date: b.end_date ?? b.date ?? b.start_date ?? '' })
export const belongs = (b: Block, user: string) => b.user_id === user || !!b.user_ids?.includes(user)

export type Piece<T = Block> = { block: T; date: string; from: number; to: number; first: boolean; last: boolean }
/** Cuts a timed block into one piece for each day it touches. */
export function pieces(b: Block, tz: string): Piece[] {
  const a = spot(b.start!, tz), z = spot(b.end!, tz); const n = dayIndex(a.date, z.date); const out: Piece[] = []
  for (let i = 0; i <= n; i++) { const from = i === 0 ? a.min : 0, to = i === n ? z.min : 1440; if (i > 0 && i === n && to === 0) break; out.push({ block: b, date: shift(a.date, i), from, to: Math.max(to, from), first: i === 0, last: false }) }
  if (out.length) out[out.length - 1]!.last = true; return out
}
export type Placed<T> = T & { left: number; width: number }
/** Side by side: things that overlap share the width, and each grows into the room that stays free beside it. `least` is the shortest height in minutes that can be read. */
export function sideBySide<T extends { from: number; to: number }>(list: T[], least = 20): Placed<T>[] {
  const end = (p: T) => Math.max(p.to, p.from + least); const all = [...list].sort((a, b) => a.from - b.from || end(b) - end(a)); const out: Placed<T>[] = []
  let group: { p: T; col: number }[] = [], until = -1
  const close = () => { const cols = Math.max(0, ...group.map((g) => g.col)) + 1; for (const g of group) { let span = 1; while (g.col + span < cols && !group.some((o) => o.col === g.col + span && o.p.from < end(g.p) && end(o.p) > g.p.from)) span++; out.push({ ...g.p, left: g.col / cols, width: span / cols }) } group = [] }
  for (const p of all) { if (p.from >= until) { close(); until = -1 } let col = 0; while (group.some((g) => g.col === col && end(g.p) > p.from)) col++; group.push({ p, col }); until = Math.max(until, end(p)) }
  close(); return out
}
export type Drag = 'move' | 'start' | 'end'
/** Where a block goes when it is dragged by `by` minutes. It never gets shorter than one step. */
export function dragged(from: number, to: number, how: Drag, by: number): [number, number] { if (how === 'move') { const a = snap(from + by); return [a, a + (to - from)] } return how === 'start' ? [Math.min(snap(from + by), to - SNAP), to] : [from, Math.max(snap(to + by), from + SNAP)] }
/** Hours outside a person's working day, as shaded stretches. */
export function closed(day: Day | undefined): [number, number][] { if (!day) return []; if (day.expected <= 0) return [[0, 1440]]; const a = minutesOf(day.day_start || '09:00'); return [[0, a], [Math.min(1440, a + Math.round(day.expected * 60) + (day.expected > 6 ? 60 : 0)), 1440]] }

/** Each kind of thing: its word, its colour when it has none of its own, and the layer that switches it. */
export const KINDS: Record<string, { label: string; color: string; layer: string }> = {
  meeting: { label: 'Meeting or call', color: '#2f7de1', layer: 'meetings' }, event: { label: 'Connected calendar', color: '#8a4fd0', layer: 'events' }, busy: { label: 'Busy', color: '#6f7872', layer: 'events' }, task: { label: 'Task', color: '#1a97a6', layer: 'tasks' },
  away: { label: 'Colleague away', color: '#d13f7f', layer: 'away' }, time: { label: 'Logged time', color: '#1f9d57', layer: 'time' }, planned: { label: 'Planned time', color: '#5a8f1f', layer: 'time' }, booking: { label: 'Booking', color: '#5b6ad6', layer: 'bookings' }, time_off: { label: 'Time off', color: '#d13f7f', layer: 'time_off' },
  holiday: { label: 'Holiday', color: '#b98900', layer: 'holidays' }, block: { label: 'Blocked time', color: '#8b6a4f', layer: 'blocks' }, deadline: { label: 'Deadline', color: '#c4342d', layer: 'deadlines' },
}
export const LAYERS: { key: string; label: string; color: string }[] = [['meetings', 'Meetings and calls', 'meeting'], ['events', 'Connected calendars', 'event'], ['tasks', 'Tasks with a time', 'task'], ['time', 'Logged and planned time', 'time'], ['bookings', 'Bookings', 'booking'], ['time_off', 'Time off', 'time_off'], ['holidays', 'Holidays', 'holiday'], ['blocks', 'Blocked time', 'block'], ['deadlines', 'Deadlines', 'deadline']].map(([key, label, k]) => ({ key: key!, label: label!, color: KINDS[k!]!.color }))
export const colorOf = (b: Block) => b.color || KINDS[b.kind]?.color || '#6f7872'
