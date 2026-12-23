'use client'
import { ChartNoAxesCombined, ChevronRight } from 'lucide-react'
import Link from 'next/link'
import { useCan, useMe } from '@/lib/data'
import { REPORTS } from '@/lib/reports'
import { Empty, ErrorState, PageFrame } from '@/components/ui'
import { Rows } from '@/components/business'

export function ReportsPage() {
  const me = useMe(); const can = useCan(); const mine = REPORTS.filter((r) => can(r.needs))
  return <PageFrame title="Reports" icon={ChartNoAxesCombined}>{me.error ? <ErrorState error={me.error} retry={() => me.refetch()} /> : !me.data ? <Rows /> : !mine.length ? <Empty title="No reports for you yet" body="Reports appear with access to time, sales or finance." /> : <div className="grid max-w-5xl gap-8">{(['Delivery', 'Money', 'Sales'] as const).map((g) => { const list = mine.filter((r) => r.group === g); return list.length > 0 && <section key={g} aria-labelledby={`r-${g}`}><h2 id={`r-${g}`} className="mb-2 text-base">{g}</h2><ul className="card grid gap-px overflow-hidden bg-line md:grid-cols-2">{list.map((r) => <li key={r.name} className="bg-surface last:odd:md:col-span-2"><Link href={`/reports/${r.name}`} className="group flex h-full items-center gap-3 px-4 py-3 hover:bg-hover"><span className="min-w-0 flex-1"><span className="block font-medium">{r.title}</span><span className="block text-sm text-ink-2">{r.about}</span></span><ChevronRight className="size-4 text-ink-3 opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100" /></Link></li>)}</ul></section> })}</div>}</PageFrame>
}
