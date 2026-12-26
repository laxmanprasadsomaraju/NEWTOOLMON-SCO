'use client'
import { CalendarClock, ChartNoAxesCombined, Lock, Plus, Search } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { useCan, useList, useMe } from '@/lib/data'
import { AREAS, LIBRARY, search, type Area } from '@/lib/report-library'
import { WIDGETS, type WidgetType } from '@/lib/widgets'
import { cn } from '@/lib/format'
import { Icon } from '@/components/icon'
import { Empty, ErrorState, Input, PageFrame, Tip } from '@/components/ui'
import { Rows, useParam } from '@/components/business'

export const EVERY: Record<string, string> = { day: 'Every day', week: 'Every week', month: 'Every month' }
const Tile = ({ href, type, title, about, end }: { href: string; type: WidgetType; title: string; about?: string | null; end?: React.ReactNode }) => <li className="bg-surface"><Link data-action="reports.reports-page.link" href={href} className="flex h-full items-start gap-3 px-4 py-3.5 hover:bg-hover"><Icon name={WIDGETS[type]?.icon ?? 'chart-no-axes-combined'} className="mt-0.5 size-4.5 shrink-0 text-accent" /><span className="min-w-0 flex-1"><span className="block font-medium">{title}</span>{about && <span className="block text-sm text-ink-2">{about}</span>}</span>{end}</Link></li>
const Grid = ({ children }: { children: React.ReactNode }) => <ul className="grid overflow-hidden rounded-lg border border-line bg-raised sm:grid-cols-2 xl:grid-cols-3 [&>li]:-mr-px [&>li]:-mb-px [&>li]:border-r [&>li]:border-b [&>li]:border-line">{children}</ul>
export function ReportsPage() {
  const me = useMe(), can = useCan(), [text, setText] = useState(''), [area, setArea] = useParam('area'), own = useList('saved_reports', { limit: 500, sort: 'name' }, can('work')).data?.data ?? []
  const mine = LIBRARY.filter((r) => can(r.needs, 'analytics')), found = search(mine, text), kept = own.filter((r) => `${r.name} ${r.description ?? ''}`.toLowerCase().includes(text.trim().toLowerCase())), areas = AREAS.filter((a) => mine.some((r) => r.area === a)), shown = (area ? [area as Area] : areas).filter((a) => found.some((r) => r.area === a))
  return <PageFrame title="Reports" icon={ChartNoAxesCombined} actions={can('work', true) && <Link data-action="reports.reports-page.new-report" href="/reports/new" className="inline-flex h-7.5 items-center gap-1.5 rounded-md bg-accent px-3 text-sm font-medium text-on-accent hover:bg-accent-hover"><Plus className="size-4" />New report</Link>}
    toolbar={<><span className="relative"><Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-ink-3" /><Input data-action="reports.reports-page.find-a-report" type="search" aria-label="Find a report" placeholder="Find a report" className="h-7.5 w-56 pl-8" value={text} onChange={(e) => setText(e.target.value)} /></span><div role="group" aria-label="Area" className="flex gap-1 overflow-x-auto">{['', ...areas].map((a) => <button data-action="reports.reports-page.all" key={a} data-item={a} aria-pressed={(area || '') === a} onClick={() => setArea(a)} className="h-7.5 shrink-0 rounded-full px-3 text-sm text-ink-2 hover:bg-hover aria-pressed:bg-accent-soft aria-pressed:font-medium aria-pressed:text-accent-ink">{a || 'All'}</button>)}</div></>}>
    {me.error ? <ErrorState error={me.error} retry={() => me.refetch()} /> : !me.data ? <Rows /> : !mine.length ? <Empty title="No reports for you yet" body="Reports appear with access to work, time, sales or finance." /> : <div className="grid gap-8">
      {!area && kept.length > 0 && <section aria-labelledby="r-own"><div className="mb-2 flex items-baseline gap-3"><h2 id="r-own" className="text-base">Yours and your team’s</h2><Link data-action="reports.reports-page.all-saved" href="/reports/saved" className="text-sm text-accent-ink hover:underline">All of them, in folders</Link></div><Grid>{kept.map((r) => <Tile key={r.id} href={`/reports/saved/${r.id}`} type={r.type} title={r.name} about={r.description} end={<span className={cn('flex gap-1.5 text-ink-3')}>{r.every !== 'never' && <Tip label={`Emailed ${EVERY[r.every]?.toLowerCase()}`}><CalendarClock className="size-4" aria-label={`Emailed ${EVERY[r.every]?.toLowerCase()}`} /></Tip>}{r.visibility === 'private' && <Tip label="Only you"><Lock className="size-4" aria-label="Only you" /></Tip>}</span>} />)}</Grid></section>}
      {shown.map((a) => <section key={a} aria-labelledby={`r-${a}`}><h2 id={`r-${a}`} className="mb-2 text-base">{a}</h2><Grid>{found.filter((r) => r.area === a).map((r) => <Tile key={r.key} href={r.href} type={r.type} title={r.title} about={r.about} />)}</Grid></section>)}
      {!shown.length && !(kept.length && !area) && <Empty title="No report matches that" body="Try fewer words, or build your own." />}</div>}</PageFrame>
}
