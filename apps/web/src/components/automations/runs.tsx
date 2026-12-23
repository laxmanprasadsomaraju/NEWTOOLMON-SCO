'use client'
import { ChevronRight } from 'lucide-react'
import type { Automation, Catalog, StepResult } from '@/lib/automation'
import { ago, date } from '@/lib/format'
import { useRows } from '@/lib/rows'
import { Drawer, Empty, ErrorState, Skeleton, StatusPill } from '@/components/ui'
import { SidePanel } from '@/components/side-panel'
import { Steps } from './try'
type Run = { id: number; status: string; ms: number | null; created_at: string; detail: { title?: string | null; actions?: StepResult[]; error?: string } | null }
export function RunsDrawer({ auto, catalog, onClose }: { auto: Automation; catalog?: Catalog; onClose: () => void }) {
  const q = useRows<Run>(['automations', 'runs', auto.id], `/automations/${auto.id}/runs?limit=200`, true, 10_000)
  return <SidePanel onClose={onClose} title={`Runs of “${auto.name}”`}>{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-40" /> : !q.data.length ? <Empty title="It hasn't run yet" body="Each run is listed here with what it did, or why it failed." /> : <ul className="divide-y divide-line">{q.data.map((r) => <li key={r.id} data-item={r.id}><details className="group"><summary data-action="automations.runs.ms" className="flex cursor-pointer list-none items-center gap-2 py-2.5"><ChevronRight className="size-4 text-ink-3 transition-transform group-open:rotate-90" /><StatusPill status={r.status} /><span className="min-w-0 flex-1 truncate text-sm">{r.detail?.title}</span><span className="text-xs text-ink-3" title={date(r.created_at, 'd MMM yyyy, HH:mm:ss')}>{ago(r.created_at)}{r.ms !== null && `, ${r.ms} ms`}</span></summary><div className="pb-3 pl-6">{r.detail?.error && <p className="text-sm text-danger">{r.detail.error}</p>}<Steps steps={r.detail?.actions ?? []} catalog={catalog} /></div></details></li>)}</ul>}</SidePanel>
}
