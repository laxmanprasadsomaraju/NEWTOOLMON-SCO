'use client'
import Link from 'next/link'
import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { ArrowRight, Check, X } from 'lucide-react'
import { api, qs } from '@/lib/api'
import { useAction } from '@/lib/data'
import { ago, cn, date } from '@/lib/format'
import { plain, type Ask, type Line } from '@/lib/agents'
import { useRows } from '@/lib/rows'
import { Button, Dialog, ErrorState, FormField, Pill, Skeleton, Textarea } from '@/components/ui'
import { Face } from './parts'

/** What waits for this person. Admins could answer more; those they find on the agent's own page. */
export const useAsks = (on = true) => useRows<Ask>(['agent-requests', 'mine'], '/agent-requests?status=pending&mine=true', on, 30_000)
const WORD: Record<string, string> = { pending: 'Waits for an answer', approved: 'Said yes', running: 'Happening now', done: 'Said yes, done', failed: "Said yes, didn't work", declined: 'Said no', withdrawn: 'Taken back', expired: 'Nobody answered in time' }
export const Lines = ({ lines, most = 40 }: { lines: Line[]; most?: number }) => <dl className="grid gap-x-3 gap-y-1.5 text-sm sm:grid-cols-[9rem_minmax(0,1fr)]">{lines.slice(0, most).map((l, i) => <div key={i} className="contents"><dt className="text-ink-3">{l.label}</dt><dd className="min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{l.from !== undefined && <><span className="text-ink-2 line-through">{plain(l.from)}</span> <ArrowRight aria-label="becomes" className="inline size-3 text-ink-3" /> </>}{plain(l.value)}</dd></div>)}</dl>

/** One question of an agent: who, what exactly, and a yes or a no. */
export function AskCard({ r, open }: { r: Ask; open?: boolean }) {
  const [no, setNo] = useState(false), [note, setNote] = useState(''), [all, setAll] = useState(!!open), few = 5
  const go = useAction((b: { decision: 'approve' | 'decline'; note?: string }) => api.post<Ask>(`/agent-requests/${r.id}/decide`, b), ['agent-requests', 'agents', 'notifications'], true), more = r.path === '/agent-limits'
  return <li data-item={r.id} data-value={r.status} className={cn('grid gap-3 px-3 py-3', open && 'bg-accent-soft')}>
    <div className="flex flex-wrap items-start gap-3"><Face color={r.agent_color} /><div className="min-w-48 flex-1"><p className="text-sm font-medium">{more ? `${r.agent_name} asks to do more` : r.title}</p><p className="text-sm text-ink-2">{r.agent_name} for {r.user_name}, {ago(r.created_at)}. Answer by {date(r.expires_at, 'EEE d MMM')}.</p>{!more && r.acts.length > 0 && <p className="mt-1 flex flex-wrap gap-1.5">{r.acts.map((a) => <Pill key={a.key}>{a.label}</Pill>)}</p>}</div>
      <div className="ml-auto flex gap-2"><Button data-action="agents.request.decline" icon={X} onClick={() => setNo(true)}>No</Button><Button data-action="agents.request.approve" variant="primary" icon={Check} loading={go.isPending && !no} onClick={() => go.mutate({ decision: 'approve' })}>{more ? 'Allow it' : 'Yes, do it'}</Button></div></div>
    {go.error && <p role="alert" className="text-sm text-danger">{go.error.message}</p>}{go.data?.status === 'failed' && <p role="alert" className="text-sm text-danger">It didn&apos;t work: {go.data.note}</p>}
    {r.preview.length > 0 && <div className="rounded-md border border-line bg-surface p-3"><Lines lines={r.preview} most={all ? 200 : few} />{r.preview.length > few && !all && <Button data-action="agents.request.show-all" size="sm" variant="ghost" className="mt-2" onClick={() => setAll(true)}>Show all {r.preview.length} lines</Button>}</div>}
    <Dialog data-action="agents.request.decline-dialog" open={no} onOpenChange={setNo} size="sm" title="Say no" footer={<><Button data-action="agents.request.keep" onClick={() => setNo(false)}>Back</Button><Button data-action="agents.request.send-no" variant="primary" loading={go.isPending} onClick={() => go.mutate({ decision: 'decline', note: note.trim() || undefined }, { onSuccess: () => setNo(false) })}>Say no</Button></>}><FormField label="Why, if it helps" hint="The agent reads this">{(p) => <Textarea data-action="agents.request.reason" {...p} rows={3} value={note} onChange={(e) => setNote(e.target.value)} />}</FormField></Dialog>
  </li>
}
/** A link to one question, whatever became of it. */
export function OneAsk({ id }: { id: string }) {
  const q = useQuery({ queryKey: ['agent-requests', 'one', id], queryFn: () => api.get<Ask>(`/agent-requests/${id}`), retry: false }); if (q.isPending) return <Skeleton className="mb-3 h-24" />
  if (!q.data) return <p className="card mb-3 p-3 text-sm text-ink-2">That question doesn&apos;t exist any more, or it isn&apos;t yours to answer.</p>; const r = q.data
  return r.can_decide ? <ul className="card mb-3 overflow-hidden"><AskCard r={r} open /></ul> : <section className="card mb-3 grid gap-2 p-3 text-sm"><p className="flex flex-wrap items-center gap-2 font-medium">{r.title}<Pill>{WORD[r.status] ?? r.status}</Pill></p><p className="text-ink-2">{r.agent_name} for {r.user_name}{r.decided_by_name && `. ${r.decided_by_name} answered ${ago(r.decided_at!)}`}{r.note && `. “${r.note}”`}</p><Lines lines={r.preview} /></section>
}
/** The questions one agent asked, open ones first to answer. */
export function Asked({ id }: { id: string }) {
  const q = useRows<Ask>(['agent-requests', 'of', id], `/agent-requests${qs({ agent_id: id, limit: 50 })}`); if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!q.data) return <Skeleton className="h-32" />
  if (!q.data.length) return <p className="text-sm text-ink-2">It hasn&apos;t asked for anything yet.</p>
  return <ul className="divide-y divide-line border-y border-line text-sm">{q.data.map((r) => <li key={r.id} data-item={r.id} className="flex flex-wrap items-center gap-3 py-2"><Link data-action="agents.asked.open" href={`/inbox?tab=approvals&request=${r.id}`} className="min-w-0 flex-1 truncate hover:underline">{r.title}</Link><Pill>{WORD[r.status] ?? r.status}</Pill><time dateTime={r.created_at} className="text-xs text-ink-3">{ago(r.created_at)}</time></li>)}</ul>
}
