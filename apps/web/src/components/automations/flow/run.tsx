'use client'
import Link from 'next/link'
import { Ban, RotateCcw } from 'lucide-react'
import { useState } from 'react'
import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { api, qs } from '@/lib/api'
import type { StepResult } from '@/lib/automation'
import { useAction } from '@/lib/data'
import { ago, date, human } from '@/lib/format'
import { unmetText, type Run } from '@/lib/workflow'
import { Button, Confirm, Empty, ErrorState, Select, Skeleton, StatusPill } from '@/components/ui'
import { SidePanel } from '@/components/side-panel'
import { useAutomations, useCatalog } from '../data'
import { Steps } from '../try'
import { Timeline } from './timeline'
const OPEN = ['running', 'waiting'], STATES = ['running', 'waiting', 'ok', 'failed', 'stopped', 'cancelled', 'skipped'], WORDS: Record<string, string> = { ok: 'Finished' }
/** Every run this person may look into, newest first. */
export function Runs({ of, onOf, open, onOpen }: { of: string | null; onOf: (id: string | null) => void; open: string | null; onOpen: (id: string | null) => void }) {
  const [status, setStatus] = useState<string | null>(null), autos = useAutomations().data ?? []
  const q = useInfiniteQuery({ queryKey: ['automations', 'all-runs', of, status], initialPageParam: undefined as number | undefined, queryFn: ({ pageParam }) => api.get<{ data: Run[]; counts: Record<string, number>; next_before: number | null }>(`/automation-runs${qs({ automation_id: of ?? undefined, status: status ?? undefined, before: pageParam, limit: 50 })}`), getNextPageParam: (l) => l.next_before ?? undefined, refetchInterval: 15_000 }), counts = q.data?.pages[0]?.counts ?? {}, rows = q.data?.pages.flatMap((p) => p.data) ?? []
  return <div className="grid gap-3"><div className="flex flex-wrap gap-2"><Select data-action="flow.run.automation" aria-label="Automation" className="h-8 w-64 max-sm:w-full" clearable placeholder="Every automation" value={of} onChange={onOf} options={autos.map((a) => ({ value: a.id, label: a.name }))} /><Select data-action="flow.run.outcome" aria-label="Outcome" className="h-8 w-48 max-sm:w-full" clearable placeholder="Any outcome" value={status} onChange={setStatus} options={STATES.map((s) => ({ value: s, label: WORDS[s] ?? human(s), hint: counts[s] ? String(counts[s]) : undefined }))} /></div>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : q.isPending ? <Skeleton className="h-60" /> : !rows.length ? <Empty title={of || status ? 'No runs match' : 'Nothing has run yet'} body="Each run is listed here with every step it took, or why it did not start." /> : <ul className="divide-y divide-line border-y border-line">{rows.map((r) => <li key={r.id} data-item={r.id}><button data-action="flow.run.goes-on" onClick={() => onOpen(String(r.id))} className="flex w-full items-center gap-3 px-1 py-2.5 text-left hover:bg-hover"><State run={r} /><span className="min-w-0 flex-1"><span className="block truncate text-sm font-medium">{r.title || r.automation}</span><span className="block truncate text-sm text-ink-2">{r.title && r.automation}{r.error && <span className="text-danger">{r.title && '. '}{r.error}</span>}{r.status === 'waiting' && r.wake_at && `${r.title ? '. ' : ''}Goes on ${date(r.wake_at, 'EEE d MMM, HH:mm')}`}</span></span><time className="shrink-0 text-xs text-ink-3" title={date(r.created_at, 'd MMM yyyy, HH:mm:ss')}>{ago(r.created_at)}</time></button></li>)}</ul>}
    {q.hasNextPage && <Button data-action="flow.run.show-older-runs" className="justify-self-center" loading={q.isFetchingNextPage} onClick={() => void q.fetchNextPage()}>Show older runs</Button>}{open && <RunPanel id={open} onClose={() => onOpen(null)} />}</div>
}
const State = ({ run }: { run: Run }) => <span className="w-24 shrink-0">{run.status === 'ok' ? <StatusPill status="completed" /> : <StatusPill status={run.status} />}</span>
/** One run from start to end, and what can be done about it. */
export function RunPanel({ id, onClose }: { id: string; onClose: () => void }) {
  const catalog = useCatalog().data, q = useQuery({ queryKey: ['automations', 'run', id], queryFn: () => api.get<Run>(`/automation-runs/${id}`), refetchInterval: (x) => (OPEN.includes(x.state.data?.status ?? '') ? 4000 : false) }), [end, setEnd] = useState(false), retry = useAction(() => api.post(`/automation-runs/${id}/retry`), ['automations']), cancel = useAction(() => api.post(`/automation-runs/${id}/cancel`), ['automations', 'notifications']), r = q.data, d = r?.detail ?? {}
  return <SidePanel onClose={onClose} title={r?.automation ?? 'Run'} actions={r && r.kind === 'workflow' && <>{r.status === 'failed' && <Button data-action="flow.run.try-again-from-here" icon={RotateCcw} loading={retry.isPending} onClick={() => retry.mutate(undefined)}>Try again from here</Button>}{OPEN.includes(r.status) && <Button data-action="flow.run.cancel-run" icon={Ban} onClick={() => setEnd(true)}>Cancel run</Button>}</>}>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !r || !catalog ? <Skeleton className="h-60" /> : <div className="grid gap-4"><dl className="grid grid-cols-[7rem_1fr] gap-x-3 gap-y-1.5 text-sm"><dt className="text-ink-2">State</dt><dd><State run={r} /></dd>{r.title && <><dt className="text-ink-2">About</dt><dd>{r.object_url ? <Link data-action="flow.run.open-title" href={r.object_url} className="text-accent-ink hover:underline">{r.title}</Link> : r.title}</dd></>}<dt className="text-ink-2">Started</dt><dd>{date(r.created_at, 'd MMM yyyy, HH:mm:ss')}{r.started_by && ` by ${r.started_by}`}</dd>{r.finished_at && <><dt className="text-ink-2">Ended</dt><dd>{date(r.finished_at, 'd MMM yyyy, HH:mm:ss')}</dd></>}{r.version && <><dt className="text-ink-2">Version</dt><dd>{r.version}</dd></>}</dl>
      {r.error && <p role="alert" className="text-sm text-danger">{r.error}</p>}{Array.isArray(d.why) && r.status === 'skipped' && <p className="text-sm">It did not go on: {d.why.map(unmetText).join('; ')}.</p>}
      {r.kind === 'workflow' ? r.status !== 'skipped' && <Timeline steps={r.steps ?? []} flow={r.definition} catalog={catalog} rest={OPEN.includes(r.status)} /> : <Steps steps={(d.actions as StepResult[]) ?? []} catalog={catalog} />}</div>}
    <Confirm data-action="flow.run.cancel-this-run" open={end} onOpenChange={setEnd} title="Cancel this run?" body="It takes no further steps. What it already did stays, and open questions are withdrawn." action="Cancel run" loading={cancel.isPending} onConfirm={() => cancel.mutate(undefined, { onSuccess: () => setEnd(false) })} /></SidePanel>
}
