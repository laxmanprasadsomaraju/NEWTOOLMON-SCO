'use client'
import Link from 'next/link'
import { useInfiniteQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api, qs } from '@/lib/api'
import { ago, date, human, num } from '@/lib/format'
import { OUTCOME, type Call, type Calls } from '@/lib/agents'
import { Button, Empty, ErrorState, Pill, Select, Skeleton } from '@/components/ui'

const HUE: Partial<Record<Call['outcome'], string>> = { failed: 'var(--warn)', refused: 'var(--danger)', asked: 'var(--accent)' }
/** Every call, refused ones too, and what changed because of them. */
export function Activity({ id }: { id: string }) {
  const [what, setWhat] = useState('all'), only = what === 'all' || what === 'changes' ? undefined : what
  const q = useInfiniteQuery({ queryKey: ['agents', 'calls', id, only], initialPageParam: undefined as number | undefined, queryFn: ({ pageParam }) => api.get<Calls>(`/agents/${id}/calls${qs({ outcome: only, before: pageParam })}`), getNextPageParam: (l) => l.next_before ?? undefined, refetchInterval: 10_000 })
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (q.isPending) return <Skeleton className="h-64" />
  const first = q.data.pages[0]!, rows = q.data.pages.flatMap((p) => p.data), calls = first.days.reduce((n, d) => n + d.calls, 0), changes = first.days.reduce((n, d) => n + d.changes, 0)
  return <div className="grid gap-3"><div className="flex flex-wrap items-center gap-3"><p className="flex-1 text-sm text-ink-2">{num(calls)} calls and {num(changes)} changed records in 30 days</p><Select data-action="agents.activity.show" aria-label="Show" className="w-44" value={what} options={[{ value: 'all', label: 'Every call' }, { value: 'changes', label: 'What it changed' }, { value: 'refused', label: 'Not allowed' }, { value: 'asked', label: 'Asked first' }, { value: 'failed', label: "Didn't work" }]} onChange={(v) => v && setWhat(v)} /></div>
    {what === 'changes' ? !first.changes.length ? <Empty title="It has changed nothing yet" /> : <ul className="divide-y divide-line border-y border-line text-sm">{first.changes.map((c) => <li key={c.id} data-item={c.id} className="flex items-center gap-3 py-2"><span className="min-w-0 flex-1 truncate">{human(c.verb)} {human(c.object_type).toLowerCase()} {c.url && c.verb !== 'deleted' ? <Link data-action="agents.activity.open-record" href={c.url} className="link">{c.title || 'open'}</Link> : c.title}</span><time dateTime={c.created_at} className="shrink-0 text-xs text-ink-3">{ago(c.created_at)}</time></li>)}</ul>
      : !rows.length ? <Empty title={what === 'all' ? 'It has made no calls yet' : 'Nothing of that kind'} body={what === 'all' ? 'Connect it, and what it does appears here.' : undefined} /> : <ul className="divide-y divide-line border-y border-line text-sm">{rows.map((c) => <li key={c.id} data-item={c.id} className="flex flex-wrap items-center gap-x-3 py-2"><span className="min-w-0 flex-1"><span className="block truncate" title={`${c.method} ${c.path}`}>{c.what}</span>{c.note && <span className="block text-ink-2">{c.note}</span>}</span>{c.outcome !== 'ok' && <Pill color={HUE[c.outcome]}>{OUTCOME[c.outcome]}</Pill>}<time dateTime={c.at} title={date(c.at, 'd MMM yyyy HH:mm:ss')} className="shrink-0 text-xs text-ink-3">{ago(c.at)}</time></li>)}</ul>}
    {what !== 'changes' && q.hasNextPage && <Button data-action="agents.activity.older" className="justify-self-center" loading={q.isFetchingNextPage} onClick={() => q.fetchNextPage()}>Show older calls</Button>}</div>
}
