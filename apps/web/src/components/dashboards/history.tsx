'use client'
/** Every version of a dashboard or saved report: who changed what and when, compared with now, and the way back. */
import { useQuery } from '@tanstack/react-query'
import { Bot, KeyRound, RotateCcw, User } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { useAction } from '@/lib/data'
import { ago, date } from '@/lib/format'
import { Button, Dialog, Empty, ErrorState, Skeleton } from '@/components/ui'
import type { Paged } from './address'

type Version = { n: number; at: string; by: string | null; by_name: string | null; source: string; through: string | null; action: string; words: string[] }
/** By hand, or by which key and whether an agent held it. */
export const howSaid = (v: Pick<Version, 'source' | 'through'>) => v.source === 'agent' ? `by an agent${v.through ? ` with the token “${v.through}”` : ''}` : v.source === 'token' ? `with the token “${v.through ?? ''}”` : v.source === 'user' ? null : 'automatically'
export function HistoryDialog({ type, id, onClose }: { type: Paged; id: string; onClose: () => void }) {
  const [most, setMost] = useState(50), at = `/history/${type}/${id}`, keys = ['history', 'dashboards', 'widgets', 'saved_reports'], q = useQuery({ queryKey: ['history', type, id, most], queryFn: () => api.get<{ data: Version[]; now: number; kept: { versions: number; days: number } }>(`${at}?limit=${most}`) }), [open, setOpen] = useState<number | null>(null), one = useQuery({ queryKey: ['history', type, id, 'one', open], enabled: open !== null, queryFn: () => api.get<{ changes: string[]; closed?: string }>(`${at}/${open}`) })
  const back = useAction((n: number) => api.post<{ undo: number }>(`${at}/${n}/restore`), keys), l = q.data?.data, go = (n: number) => back.mutate(n, { onSuccess: (r) => { setOpen(null); toast.success(`Back to version ${n}`, { action: { label: 'Undo', onClick: () => back.mutate(r.undo) } }) } })
  return <Dialog data-action="dashboards.history.dialog" open onOpenChange={onClose} title="History" description="Every change, with who made it. Going back is a change too, so you can undo it. Who has access never changes with it.">
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !l ? <Skeleton className="h-64" /> : !l.length ? <Empty title="No changes yet" /> : <><ol className="max-h-[55vh] divide-y divide-line overflow-y-auto border-y border-line">{l.map((v) => { const how = howSaid(v), Sign = v.source === 'agent' ? Bot : v.source === 'token' ? KeyRound : User; return <li key={v.n} data-item={v.n} className="py-3"><div className="flex items-start gap-3"><Sign className="mt-0.5 size-4 shrink-0 text-ink-3" aria-hidden /><div className="min-w-0 flex-1"><p className="text-sm">{v.words.map((w, k) => <span key={k} className="block">{w}</span>)}</p><p className="mt-0.5 text-xs text-ink-3" title={date(v.at, 'd MMM yyyy, HH:mm')}>{v.n === q.data!.now ? 'Now' : `Version ${v.n}`} · {v.by_name ?? 'Keystead'}{how && ` ${how}`} · {ago(v.at)}</p></div>{v.n !== q.data!.now && <Button data-action="dashboards.history.compare" data-item={v.n} size="sm" variant="ghost" aria-expanded={open === v.n} onClick={() => setOpen(open === v.n ? null : v.n)}>Compare</Button>}</div>
      {open === v.n && <div className="mt-2 ml-7 grid gap-2 rounded-md bg-sunken p-3 text-sm">{one.error ? <p role="alert" className="text-danger">{one.error.message}</p> : !one.data ? <Skeleton className="h-10" /> : one.data.changes.length ? <><p className="font-medium">From this version to now</p><ul className="grid gap-0.5 text-ink-2">{one.data.changes.map((c, k) => <li key={k}>{c}</li>)}</ul></> : <p>It is the same as now.</p>}{one.data?.closed && <p className="text-ink-3">{one.data.closed}</p>}{!!one.data?.changes.length && !one.data.closed && <Button data-action="dashboards.history.go-back" className="w-fit" icon={RotateCcw} loading={back.isPending} onClick={() => go(v.n)}>Go back to this version</Button>}</div>}</li> })}</ol>
      <div className="mt-3 flex items-center gap-3"><p className="flex-1 text-xs text-ink-3">The last {q.data!.kept.versions} versions are kept, for {q.data!.kept.days} days.</p>{l.length === most && most < 200 && <Button data-action="dashboards.history.more" size="sm" onClick={() => setMost(200)}>Show older ones</Button>}</div></>}</Dialog>
}
