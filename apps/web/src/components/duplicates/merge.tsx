'use client'
import { useQuery } from '@tanstack/react-query'
import { ArrowLeftRight } from 'lucide-react'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { useAction, useMembers } from '@/lib/data'
import { choices, fieldLabel, mergeValues, picked, show, type FieldPair, type MergePreview, type Pick } from '@/lib/duplicates'
import { cn, date } from '@/lib/format'
import { Rows } from '@/components/business'
import { Button, Dialog, ErrorState } from '@/components/ui'
export type Two = { resource: string; keep: string; remove: string }
const TOUCHED = ['duplicates', 'companies', 'contacts', 'products', 'deals', 'projects', 'events', 'documents', 'links']
export function useUndo() { return useAction((id: string) => api.post<{ note: string }>(`/duplicates/merges/${id}/undo`), TOUCHED) }
/** Side by side: which one stays, and which value wins where they differ. */
export function MergeDialog({ two, onClose, onDone }: { two: Two | null; onClose: () => void; onDone?: (keep: string) => void }) {
  const [at, setAt] = useState(two), [picks, setPicks] = useState<Record<string, Pick>>({}); useEffect(() => { setAt(two); setPicks({}) }, [two])
  const q = useQuery({ queryKey: ['duplicates', 'merge-preview', at], enabled: !!at, retry: false, staleTime: 0, gcTime: 0, queryFn: () => api.post<MergePreview>('/duplicates/merge-preview', at) }), v = q.data, people = useMembers().data ?? [], undo = useUndo()
  const merge = useAction(() => api.post<MergePreview>('/duplicates/merge', { ...at, values: mergeValues(v!.fields, picks) }), TOUCHED, true)
  const swap = () => { setPicks({}); merge.reset(); setAt((x) => x && { ...x, keep: x.remove, remove: x.keep }) }
  const go = () => merge.mutate(undefined, { onSuccess: (r) => { toast.success(`Merged into ${r.keep.title}`, { duration: 10_000, action: { label: 'Undo', onClick: () => undo.mutate(r.merge_id!, { onSuccess: (u) => toast.success(u.note || 'The merge was undone') }) } }); onDone?.(r.keep.id); onClose() } })
  const say = (f: FieldPair, x: unknown, text?: string | null) => show(x, text ?? people.find((m) => m.user_id === x)?.name), differ = v?.fields.filter((f) => !f.same) ?? [], alike = v?.fields.filter((f) => f.same) ?? [], stop = v?.blockers ?? []
  return <Dialog data-action="duplicates.merge" size="lg" open={!!two} onOpenChange={(o) => !o && onClose()} title="Merge two records" description="Everything that belongs to one moves to the other. Old links and ids keep working." footer={<><Button data-action="duplicates.merge.cancel" onClick={onClose}>Cancel</Button><Button data-action="duplicates.merge.confirm" variant="primary" loading={merge.isPending} disabled={!v || !!stop.length || q.isFetching} onClick={go}>Merge</Button></>}>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !v ? <Rows n={6} /> : <div className="grid gap-4">
      {merge.error && <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger">{merge.error.message}</p>}
      {stop.length > 0 && <div role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger"><p className="font-medium">These can’t be merged</p>{stop.map((b) => <p key={b}>{b}</p>)}</div>}
      <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-2">{(['keep', 'remove'] as const).map((s) => <div key={s} data-item={s} className={cn('min-w-0 rounded-lg border px-3 py-2.5', s === 'keep' ? 'order-1 border-accent bg-accent-soft' : 'order-3 border-line')}><p className="text-xs text-ink-2">{s === 'keep' ? 'Stays' : 'Goes into it'}</p><p className="font-medium break-words">{v[s].title || 'Untitled'}</p><p className="text-xs text-ink-2">Added {date(v[s].created_at)}</p></div>)}<Button data-action="duplicates.merge.swap" size="icon" className="order-2" aria-label="Keep the other one" title="Keep the other one" onClick={swap}><ArrowLeftRight /></Button></div>
      {differ.length > 0 && <section><h3 className="mb-1 text-sm font-medium">Where they differ</h3><div className="divide-y divide-line border-y border-line">{differ.map((f) => { const c = choices(f), now = picks[f.field] ?? c.suggested, label = fieldLabel(f.field); return <fieldset key={f.field} data-item={f.field} className="grid gap-1 py-2 sm:grid-cols-[8rem_1fr] sm:items-start"><legend className="sr-only">{label}</legend><span aria-hidden className="pt-1.5 text-sm text-ink-2">{label}</span><div className="grid grid-cols-2 gap-1.5">{c.options.map((o) => { const text = say(f, picked(f, o), o === 'keep' ? f.keep_text : o === 'remove' ? f.remove_text : null); return <label key={o} data-item={o} data-value={o} className={cn('flex min-w-0 cursor-pointer items-start gap-2 rounded-md border px-2.5 py-1.5 text-sm has-focus-visible:outline-2 has-focus-visible:outline-accent', now === o ? 'border-accent bg-accent-soft' : 'border-line hover:bg-hover', o === 'both' && 'col-span-2')}><input data-action="duplicates.merge.value" type="radio" name={f.field} className="mt-0.5 accent-accent" checked={now === o} onChange={() => setPicks((p) => ({ ...p, [f.field]: o }))} /><span className="min-w-0 break-words whitespace-pre-line">{o === 'both' && <span className="block text-xs text-ink-2">Both</span>}{text || <span className="text-ink-3">Empty</span>}</span></label> })}</div></fieldset> })}</div></section>}
      {alike.length > 0 && <p className="text-sm text-ink-2">The same in both: {alike.map((f) => fieldLabel(f.field).toLowerCase()).join(', ')}.</p>}
      {v.moved.length > 0 && <p className="text-sm"><span className="font-medium">Moves along: </span><span className="text-ink-2">{v.moved.map((m) => `${m.label.toLowerCase()} (${m.count})`).join(', ')}</span></p>}
      {v.warnings.length > 0 && <ul className="grid gap-1 rounded-md bg-warn-soft px-3 py-2 text-sm">{v.warnings.map((w) => <li key={w}>{w}</li>)}</ul>}
      {!stop.length && <p className="text-xs text-ink-3">You can undo this for {v.undo_days} days.</p>}</div>}
  </Dialog>
}
