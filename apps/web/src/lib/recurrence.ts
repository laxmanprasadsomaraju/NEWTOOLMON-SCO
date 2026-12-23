/** Repeat rules as `recurring_rules.rrule` stores them. */
export type Rule = { freq: 'daily' | 'weekly' | 'monthly' | 'yearly'; interval?: number; weekday?: number; day?: number }
const DAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'], UNIT = { daily: 'day', weekly: 'week', monthly: 'month', yearly: 'year' }
export const weekdays = DAYS.map((label, i) => ({ value: String(i + 1), label }))
const nth = (n: number) => `${n}${n % 100 >= 11 && n % 100 <= 13 ? 'th' : ['th', 'st', 'nd', 'rd'][n % 10] ?? 'th'}`
/** "Every 2 weeks on Monday", "Every month on the 15th". */
export function describe(r: Rule | null | undefined): string {
  if (!r?.freq || !UNIT[r.freq]) return 'Not set'
  const n = r.interval ?? 1, every = n === 1 ? `Every ${UNIT[r.freq]}` : `Every ${n} ${UNIT[r.freq]}s`
  if (r.freq === 'weekly' && r.weekday) return `${every} on ${DAYS[r.weekday - 1]}`
  if (r.freq === 'monthly' && r.day) return `${every} on the ${r.day >= 31 ? 'last day' : nth(r.day)}`
  return every
}
/** Keeps only what the frequency uses, so a rule never carries a stale weekday. */
export const cleanRule = (r: Rule): Rule => ({ freq: r.freq, interval: Math.max(1, Math.min(366, Math.round(r.interval || 1))), ...(r.freq === 'weekly' && r.weekday && { weekday: r.weekday }), ...(r.freq === 'monthly' && r.day && { day: r.day }) })
