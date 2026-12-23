export type Rule = { freq: 'daily' | 'weekly' | 'monthly' | 'yearly'; interval?: number; weekday?: number; day?: number }
export const WEEKDAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']
const UNIT = { daily: 'day', weekly: 'week', monthly: 'month', yearly: 'year' } as const
/** "Every 2 weeks on Monday". */
export function ruleText(r?: Partial<Rule> | null): string {
  if (!r?.freq || !UNIT[r.freq]) return 'No schedule'; const n = r.interval ?? 1, every = n > 1 ? `Every ${n} ${UNIT[r.freq]}s` : `Every ${UNIT[r.freq]}`
  if (r.freq === 'weekly' && r.weekday) return `${every} on ${WEEKDAYS[r.weekday - 1]}`
  return r.freq === 'monthly' && r.day ? `${every} on day ${r.day}${r.day > 28 ? ', or the last day' : ''}` : every
}
