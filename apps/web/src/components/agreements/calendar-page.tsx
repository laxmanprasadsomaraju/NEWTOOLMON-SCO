'use client'
import { CalendarClock } from 'lucide-react'
import Link from 'next/link'
import { useList, useSave } from '@/lib/data'
import { cn, date, iso } from '@/lib/format'
import { Checkbox, Empty, ErrorState, PageFrame, Skeleton, Tabs } from '@/components/ui'
import { Gate, useParam } from '@/components/business'
import { contractDates } from '@/lib/agreements/calendar'
import { CRUMB } from './templates-page'

function View() {
  const [span, setSpan] = useParam('span', '12'), today = iso(new Date()), end = new Date(); end.setMonth(end.getMonth() + Number(span)); const until = iso(end)
  const a = useList('agreements', { filter: { and: [{ field: 'status', op: 'eq', value: 'completed' }, { field: 'end_date', op: 'gte', value: today }] }, sort: 'end_date', limit: 500 }), o = useList('obligations', { filter: { and: [{ field: 'status', op: 'eq', value: 'open' }, { field: 'due_date', op: 'lte', value: until }] }, sort: 'due_date', limit: 500 }), done = useSave('obligations'), err = a.error ?? o.error
  const rows = contractDates(a.data?.data ?? [], o.data?.data ?? [], until), months = [...new Set(rows.map((r) => r.on.slice(0, 7)))]
  return <PageFrame title="Contract calendar" icon={CalendarClock} crumbs={[CRUMB]} toolbar={<Tabs data-action="agreements.calendar-page.tabs" value={span} onChange={setSpan} tabs={[{ value: '3', label: '3 months' }, { value: '12', label: '12 months' }, { value: '36', label: '3 years' }]} />}>
    {err ? <ErrorState error={err} retry={() => { void a.refetch(); void o.refetch() }} /> : !a.data || !o.data ? <Skeleton className="h-80" /> : !rows.length ? <Empty icon={CalendarClock} title="Nothing coming up" body="Notice dates, ends, renewals and obligations of signed agreements appear here." /> : <div className="grid max-w-3xl gap-7">{months.map((m) => <section key={m}><h2 className="mb-2 text-base">{date(`${m}-01`, 'MMMM yyyy')}</h2><ul className="card divide-y divide-line">{rows.filter((r) => r.on.startsWith(m)).map((r) => <li key={r.key} data-item={r.key} className="flex items-center gap-3 px-3 py-2.5 text-sm">{r.obligation ? <Checkbox data-action="agreements.calendar-page.done" label={`Done: ${r.what}`} checked={false} onChange={() => done.mutate({ id: r.obligation!, status: 'done' })} /> : <span className="w-4" />}<span className={cn('w-14 shrink-0 text-ink-2', r.on < today && 'text-danger')}>{date(r.on, 'd MMM')}</span><div className="min-w-0 flex-1"><p className="truncate font-medium">{r.what}</p><Link data-action="agreements.calendar-page.open-agreements" href={`/agreements/${r.agreement}`} className="block truncate text-ink-2 hover:underline">{r.title}</Link></div></li>)}</ul></section>)}</div>}</PageFrame>
}
export function CalendarPage() { return <Gate module="agreements" title="Contract calendar"><View /></Gate> }
