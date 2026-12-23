'use client'
import { date, human } from '@/lib/format'
import type { Report } from '@/lib/privacy'
/** What an erase removes, what stays and why. The same list before and after. */
export function EraseReport({ report }: { report: Report }) {
  const { goes, stays, notes } = report
  return <div className="grid gap-4 text-sm">
    <section><h3 className="mb-1 font-medium">Goes</h3>{goes.length ? <ul className="divide-y divide-line border-y border-line">{goes.map((g) => <li key={g.what + g.how} className="flex gap-3 py-1.5"><span className="min-w-0 flex-1">{g.what}</span><span className="text-ink-2">{human(g.how)} ({g.count})</span></li>)}</ul> : <p className="text-ink-2">Nothing.</p>}</section>
    <section><h3 className="mb-1 font-medium">Stays</h3>{stays.length ? <ul className="divide-y divide-line border-y border-line">{stays.map((s) => <li key={s.what + s.why} className="py-1.5"><div className="flex gap-3"><span className="min-w-0 flex-1">{s.what}</span><span className="text-ink-2">{s.count}</span></div><p className="text-ink-2">{s.why}{s.until && `, until ${date(s.until)}`}</p></li>)}</ul> : <p className="text-ink-2">Nothing.</p>}</section>
    {notes.length > 0 && <ul className="grid gap-1 rounded-md bg-sunken px-3 py-2 text-ink-2">{notes.map((n) => <li key={n}>{n}</li>)}</ul>}
  </div>
}
