'use client'
/** A task from anywhere: what, and if need be where, until when and who. The engine finds the columns. */
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { addDays } from 'date-fns'
import { useRouter } from 'next/navigation'
import { useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { useAction, useMe, useMembers } from '@/lib/data'
import { iso } from '@/lib/format'
import { Button, Dialog, FormField, Input, Select } from '@/components/ui'

export type Place = { board_id: string; name: string; project: { id: string; name: string; client: string | null } | null; people: boolean; date: boolean; last_used: string | null }
type Made = { id: string; name: string; board_id: string; board_name: string; url: string }
type Task = { name: string; board_id?: string; due?: string; people?: string[] }
export const usePlaces = (on = true) => useQuery({ queryKey: ['task-places'], queryFn: () => api.get<{ data: Place[] }>('/tasks/places'), select: (d) => d.data, enabled: on, staleTime: 30_000 })
/** A project may have more than one board, and only then does the board's name matter. */
export const placeName = (p: Place, l: Place[] = []) => { const n = p.project?.name ?? p.name; return l.some((x) => x !== p && (x.project?.name ?? x.name) === n) && p.name !== n ? `${n} · ${p.name}` : n }
/** Where a new task goes when nobody says: the page one is on, else the place used last, else the only one there is. */
export const placeFor = (l: Place[], path: string) => { const at = /^\/(boards|projects)\/([0-9a-f-]{36})/.exec(path); return (at && l.find((p) => (at[1] === 'boards' ? p.board_id : p.project?.id) === at[2])) || (l[0]?.last_used || l.length === 1 ? l[0] : undefined) }
export function useAddTask() {
  const qc = useQueryClient(), router = useRouter()
  return useAction(async (t: Task) => { const r = await api.post<Made>('/tasks', t); void qc.invalidateQueries({ queryKey: ['board', r.board_id] }); toast(`${r.name} is on ${r.board_name}`, { action: { label: 'Open', onClick: () => router.push(r.url) } }); return r }, ['my-work', 'task-places', 'my-tasks', 'timesheets'])
}
export function NewTask({ open, name: first = '', path, onClose }: { open: boolean; name?: string; path: string; onClose: () => void }) {
  const me = useMe().data!.user.id, places = usePlaces(open), members = (useMembers().data ?? []).filter((m) => m.active && m.role !== 'guest'), add = useAddTask(), box = useRef<HTMLInputElement>(null)
  const [name, setName] = useState(''), [at, setAt] = useState<string | null>(null), [due, setDue] = useState(''), [who, setWho] = useState<string | null>(null)
  useEffect(() => { if (open) { setName(first); setAt(null); setDue(''); setWho(me); add.reset() } }, [open]) // eslint-disable-line react-hooks/exhaustive-deps
  const l = places.data ?? [], place = l.find((p) => p.board_id === at) ?? placeFor(l, path), now = new Date(), days = [['Today', now], ['Tomorrow', addDays(now, 1)], ['Next Monday', addDays(now, ((8 - now.getDay()) % 7) || 7)]] as const
  const ok = !!name.trim() && !!place, save = (more: boolean) => { if (!ok || add.isPending) return; add.mutate({ name: name.trim(), board_id: place.board_id, due: (place.date && due) || undefined, people: place.people ? (who ? [who] : []) : undefined }, { onSuccess: () => { if (more) { setName(''); box.current?.focus() } else onClose() } }) }
  return <Dialog data-action="boards.new-task" open={open} onOpenChange={onClose} title="New task" footer={<><Button data-action="boards.new-task.add-and-next" disabled={!ok || add.isPending} onClick={() => save(true)}>Add and next</Button><Button data-action="boards.new-task.add" variant="primary" disabled={!ok} loading={add.isPending} onClick={() => save(false)}>Add task</Button></>}>
    <form className="grid gap-3 sm:grid-cols-2" onSubmit={(e) => { e.preventDefault(); save(false) }}>
      <FormField className="sm:col-span-2" label="What is there to do?">{(p) => <Input data-action="boards.new-task.name" {...p} ref={box} autoFocus value={name} maxLength={500} onChange={(e) => setName(e.target.value)} />}</FormField>
      <FormField className="sm:col-span-2" label="Where" hint={places.data && !l.length ? 'There is no board you can add tasks to yet. Make a board or a project first.' : undefined}>{(p) => <Select data-action="boards.new-task.where" {...p} value={place?.board_id ?? null} onChange={setAt} placeholder={places.isPending ? 'Loading…' : 'Choose a project or board'} options={l.map((x) => ({ value: x.board_id, label: placeName(x, l), hint: x.project ? x.project.client ?? undefined : 'Board' }))} />}</FormField>
      {(!place || place.date) && <FormField label="Due">{(p) => <div className="grid gap-1.5"><Input data-action="boards.new-task.due" {...p} type="date" value={due} onChange={(e) => setDue(e.target.value)} /><div className="flex flex-wrap gap-1.5">{days.map(([label, d]) => <Button key={label} data-action="boards.new-task.day" data-item={iso(d)} size="sm" aria-pressed={due === iso(d)} className={due === iso(d) ? 'border-ink' : undefined} onClick={() => setDue(due === iso(d) ? '' : iso(d))}>{label}</Button>)}</div></div>}</FormField>}
      {(!place || place.people) && <FormField label="Who">{(p) => <Select data-action="boards.new-task.who" {...p} clearable placeholder="Nobody yet" value={who} onChange={setWho} options={members.map((m) => ({ value: m.user_id, label: m.user_id === me ? `${m.name} (you)` : m.name }))} />}</FormField>}
      <button data-action="boards.new-task.submit" type="submit" className="hidden" /></form></Dialog>
}
