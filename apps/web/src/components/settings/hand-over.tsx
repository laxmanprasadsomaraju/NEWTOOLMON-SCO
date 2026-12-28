'use client'
/** What someone still has open, and a colleague to take it. */
import { useState } from 'react'
import Link from 'next/link'
import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import { useAction } from '@/lib/data'
import { coverUrl } from '@/components/cover/lib'
import { RefPicker } from '@/components/records'
import { Button, Checkbox, Dialog, Empty, ErrorState, FormField, Skeleton } from '@/components/ui'

type Work = { kind: string; label: string; count: number }
type Open = { total: number; work: Work[]; on_private_boards: number }
type Moved = { moved: Work[]; total: number; left: { kind: string; id: string; why: string }[] }
export function HandOver({ user, name, onClose }: { user: string; name: string; onClose: () => void }) {
  const q = useQuery({ queryKey: ['open-work', user], queryFn: () => api.get<Open>(`/org/members/${user}/open-work`), staleTime: 0 }), [to, setTo] = useState<string | null>(null), [skip, setSkip] = useState<string[]>([]), work = q.data?.work ?? [], kinds = work.map((w) => w.kind).filter((k) => !skip.includes(k))
  const give = useAction(() => api.post<Moved>(`/org/members/${user}/hand-over`, { to, kinds }), ['members', 'open-work', 'projects', 'companies', 'contacts', 'deals', 'boards', 'items']), r = give.data
  return <Dialog data-action="settings.hand-over.dialog" open onOpenChange={onClose} title={`Hand over ${name}'s work`} footer={r || (q.data && !q.data.total) ? <Button data-action="settings.hand-over.done" variant="primary" onClick={onClose}>Done</Button> : <><Button data-action="settings.hand-over.cancel" onClick={onClose}>Not now</Button><Button data-action="settings.hand-over.give" variant="primary" disabled={!to || !kinds.length || to === user} loading={give.isPending} onClick={() => give.mutate(undefined)}>Hand over</Button></>}>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-40" /> : r ? <div className="grid gap-3 text-sm"><p>{r.total} handed over.</p>{r.left.length > 0 && <div><p className="font-medium">{r.left.length} stayed with {name}:</p><ul className="mt-1 list-disc pl-5 text-ink-2">{[...new Set(r.left.map((l) => l.why))].slice(0, 5).map((w) => <li key={w}>{w}</li>)}</ul></div>}</div>
      : !q.data.total ? <Empty title="Nothing open" body={`${name} has no unfinished work${q.data.on_private_boards ? `, apart from ${q.data.on_private_boards} on private boards you can't open` : ''}.`} />
      : <div className="grid gap-4"><p className="text-sm text-ink-2">Everything unfinished moves to one colleague. Finished work, logged time and sent documents keep {name}'s name. <Link data-action="settings.hand-over.split" className="link" href={coverUrl({ user, good: true })}>Split it between several</Link></p><FormField label="Who takes over">{(p) => <RefPicker data-action="settings.hand-over.to" {...p} resource="users" value={to} onChange={(v) => setTo(v)} />}</FormField>{to === user && <p role="alert" className="text-sm text-danger">Choose somebody else.</p>}
        <ul className="divide-y divide-line border-y border-line">{work.map((w) => <li key={w.kind} data-item={w.kind}><label className="flex items-center gap-3 py-2 text-sm"><Checkbox data-action="settings.hand-over.kind" label={w.label} checked={!skip.includes(w.kind)} onChange={(on) => setSkip(on ? skip.filter((k) => k !== w.kind) : [...skip, w.kind])} /><span className="flex-1">{w.label}</span><span className="text-ink-2 tabular-nums">{w.count}</span></label></li>)}</ul>{q.data.on_private_boards > 0 && <p className="text-sm text-ink-2">{q.data.on_private_boards} more on private boards you can't open. The owners of those boards decide about them.</p>}</div>}</Dialog>
}
