'use client'
import { useQuery } from '@tanstack/react-query'
import { useRouter, useSearchParams } from 'next/navigation'
import { api } from '@/lib/api'
import { useCan } from '@/lib/data'
import { ago, human, num } from '@/lib/format'
import type { Job, Source } from '@/lib/import-map'
import { useRows } from '@/lib/rows'
import { Button, Empty, ErrorState, PageFrame, Skeleton, StatusPill } from '@/components/ui'
import { LargeFiles } from './large'
import { Mapping } from './mapping'
import { Reading, Result, Running } from './progress'
import { SourcePick } from './source'
const LABEL: Record<string, string> = { draft: 'Ready to map', analyzing: 'Reading', running: 'Importing', done: 'Done', failed: 'Failed', rolled_back: 'Undone' }
export function ImportPage() {
  const sp = useSearchParams(), router = useRouter(), id = sp.get('job'), board = sp.get('board') ?? undefined, can = useCan()('work', true), open = (j: string | null) => router.push(j ? `/import?job=${j}${board ? `&board=${board}` : ''}` : '/import')
  const q = useQuery({ queryKey: ['import', 'job', id], queryFn: () => api.get<Job>(`/import/${id}`), enabled: !!id, refetchInterval: (x) => (x.state.data && ['analyzing', 'running'].includes(x.state.data.status) ? 1500 : false) }), job = q.data ? { ...q.data, id: q.data.id ?? id! } : undefined
  if (!can) return <PageFrame title="Import data"><Empty title="You can't import here" body="Ask an admin for permission to create work." /></PageFrame>
  return <PageFrame title="Import data" crumbs={id ? [{ label: 'Import data', href: '/import' }] : undefined} actions={id && <Button data-action="import.start-another" onClick={() => open(null)}>Start another</Button>}>{!id ? <div className="grid gap-10"><SourcePick onStarted={open} /><LargeFiles /><History onOpen={open} /></div> : q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !job ? <Skeleton className="h-72" /> : job.status === 'analyzing' ? <Reading job={job} /> : job.status === 'running' ? <Running job={job} /> : job.status === 'draft' ? (job.tables.length ? <Mapping key={job.id} job={job} board={board} onStarted={() => void q.refetch()} /> : <Empty title="Nothing to import" body="The file or account had no rows we could read." action={<Button data-action="import.try-another" onClick={() => open(null)}>Try another</Button>} />) : <Result job={job} again={() => open(null)} />}</PageFrame>
}
function History({ onOpen }: { onOpen: (id: string) => void }) {
  const q = useRows<Job>(['import', 'list'], '/import?limit=50'), sources = useQuery<Source[]>({ queryKey: ['import', 'sources'], enabled: false }).data ?? []; if (q.error || !q.data?.length) return null
  return <section><h2 className="mb-2 text-base">Earlier imports</h2><ul className="divide-y divide-line border-y border-line">{q.data.map((j) => <li key={j.id} data-item={j.id}><button data-action="import.created" onClick={() => onOpen(j.id)} className="flex w-full items-center gap-3 py-2.5 text-left hover:bg-hover"><span className="min-w-0 flex-1"><span className="block truncate font-medium">{j.name ?? sources.find((s) => s.key === j.source)?.label ?? human(j.source)}</span><span className="text-sm text-ink-2">{sources.find((s) => s.key === j.source)?.label ?? human(j.source)}{j.stats?.created ? `, ${num(j.stats.created)} created` : ''}</span></span><StatusPill status={LABEL[j.status] ?? j.status} /><span className="w-24 text-right text-xs text-ink-3">{ago(j.created_at)}</span></button></li>)}</ul></section>
}
