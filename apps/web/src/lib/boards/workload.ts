/** Spreads each item's effort evenly over the working days it spans, per person. */
import { dayNum, fromDayNum, weekday, type DateRange } from './dates'
export type Task = { id: string; people: string[]; span: DateRange; effort: number }
export type Load = Map<string, Map<string, { total: number; ids: string[] }>>
export function spread(tasks: Task[], from: string, to: string, workdays = [1, 2, 3, 4, 5]): Load {
  const out: Load = new Map(), lo = dayNum(from), hi = dayNum(to)
  for (const t of tasks) {
    const a = dayNum(t.span.start), b = Math.min(dayNum(t.span.end), a + 3650), all: number[] = []; for (let d = a; d <= b; d++) if (workdays.includes(weekday(fromDayNum(d)))) all.push(d)
    // Work planned only on days off still has to show up somewhere.
    const days = all.length ? all : [a], share = t.effort / days.length / Math.max(1, t.people.length)
    for (const p of t.people) for (const d of days) if (d >= lo && d <= hi) { let m = out.get(p); if (!m) out.set(p, (m = new Map())); const k = fromDayNum(d), c = m.get(k) ?? { total: 0, ids: [] }; c.total += share; c.ids.push(t.id); m.set(k, c) }
  }
  return out
}
