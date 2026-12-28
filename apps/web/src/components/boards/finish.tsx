'use client'
/** Changing the status of an assigned task from a list, and the circle that finishes it in one click. Both can be taken back. */
import { useQueryClient } from '@tanstack/react-query'
import { Check } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { options } from '@/lib/boards/cells'
import type { Column } from '@/lib/boards/types'
import { cn } from '@/lib/format'

export type Stated = { id: string; name: string; board_id: string; status?: { column: string; option: string | null } | null; columns?: Column[] }
type Data = { buckets: Record<string, Stated[]> }
/** The status that means done, if the board has one and it isn't set already. */
export const doneOption = (w: Stated) => (w.status && w.columns?.[0] ? options(w.columns[0]).find((o) => o.done)?.id : undefined)
/** Finished tasks stay where they are, struck through, so that the list does not jump and a slip is easy to undo. */
export function useFinish() {
  const qc = useQueryClient(), [done, setDone] = useState<Set<string>>(new Set())
  const mark = (id: string, on: boolean) => setDone((s) => { const n = new Set(s); if (on) n.add(id); else n.delete(id); return n })
  const set = async (w: Stated, option: string) => {
    const before = w.status!.option, is = (o: string | null) => !!options(w.columns![0]!).find((x) => x.id === o)?.done, put = (o: string | null) => { qc.setQueryData<Data>(['my-work'], (d) => d && { ...d, buckets: Object.fromEntries(Object.entries(d.buckets).map(([k, l]) => [k, l.map((x) => (x.id === w.id ? { ...x, status: { ...x.status!, option: o } } : x))])) }); mark(w.id, is(o)) }
    const send = (o: string | null) => api.patch(`/items/${w.id}`, { cells: { [w.status!.column]: o } }), fresh = () => qc.invalidateQueries({ queryKey: ['board', w.board_id] }); put(option)
    try { await send(option); void fresh(); if (is(option)) toast(`${w.name} is done`, { action: { label: 'Undo', onClick: () => { put(before); void send(before).then(fresh).catch((e: Error) => { put(option); toast.error(e.message) }) } } }) } catch (e) { put(before); toast.error((e as Error).message) }
  }
  return { done, set }
}
export function Finish({ w, done, set }: { w: Stated; done: boolean; set: (w: Stated, option: string) => Promise<void> }) {
  const o = doneOption(w); if (!o) return null
  return <button type="button" data-action="boards.finish.done" data-item={w.id} disabled={done} aria-label={done ? `${w.name} is done` : `Mark ${w.name} as done`} onClick={() => void set(w, o)} className="group/f grid size-8 shrink-0 place-items-center rounded-full"><span className={cn('grid size-4.5 place-items-center rounded-full border border-line-strong text-transparent transition-colors group-hover/f:border-ink group-hover/f:text-ink-3', done && 'border-ink bg-ink text-surface!')}><Check className="size-3" strokeWidth={3} /></span></button>
}
