'use client'
import { useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError } from '@/lib/api'
import { sheetChanges, type Certified, type Line, type Person } from '@/lib/context'
import { useAction, useMembers } from '@/lib/data'
import { num } from '@/lib/format'
import { Button, Checkbox, Dialog, Input, SearchInput, Select, Textarea } from '@/components/ui'

export type Entry = { ref: string; name: string; body?: string; also?: string[]; owner?: Person | null; certified?: Certified | null; /** Its text can't be changed here. */ fixed?: boolean }
const STEP = 40
/** One thing or many: meaning, other names, who looks after it and whether it is right. Only what was touched is sent, all at once. */
export function Sheet({ title, list, onClose }: { title: string; list: Entry[]; onClose: () => void }) {
  const [v, set] = useState<Record<string, Line>>({}), [q, setQ] = useState(''), [most, setMost] = useState(STEP), [wrong, setWrong] = useState<{ ref?: string; message: string } | null>(null), members = useMembers().data ?? [], w = q.trim().toLowerCase(), l = list.filter((e) => !w || [e.name, e.body, ...(e.also ?? [])].join(' ').toLowerCase().includes(w))
  const changes = sheetChanges(list, v), save = useAction((b: object) => api.post('/context/many', b), ['context', 'ontology'], true), put = (ref: string, x: Line) => set((s) => ({ ...s, [ref]: { ...s[ref], ...x } }))
  const go = () => save.mutate({ changes: changes.slice(0, 200) }, { onSuccess: () => { toast.success(changes.length === 1 ? 'Saved' : `${num(Math.min(200, changes.length))} changed`); onClose() }, onError: (e) => { const i = e instanceof ApiError ? e.field?.match(/^changes\.(\d+)/)?.[1] : undefined; setWrong({ ref: i ? changes[Number(i)]?.ref : undefined, message: e.message }) } })
  return <Dialog data-action="context.sheet" size="xl" open onOpenChange={(o) => !o && onClose()} title={title} description="People read this here, and agents before they answer. Every change is kept in the history." footer={<><span className="mr-auto text-sm text-ink-3" role="status">{changes.length ? `${num(changes.length)} to save` : ''}</span><Button data-action="context.sheet.cancel" onClick={onClose}>Cancel</Button><Button data-action="context.sheet.save" variant="primary" disabled={!changes.length} loading={save.isPending} onClick={go}>Save</Button></>}>
    <div className="@container grid gap-3 text-sm">{list.length > 8 && <SearchInput data-action="context.sheet.find" value={q} onChange={(x) => { setQ(x); setMost(STEP) }} placeholder="Find one" />}{wrong && !wrong.ref && <p role="alert" className="text-danger">{wrong.message}</p>}
      <ul className="divide-y divide-line border-y border-line">{l.slice(0, most).map((e) => { const x = v[e.ref] ?? {}, ok = !!e.certified && !e.certified.outdated, text = x.body ?? e.body ?? ''; return <li key={e.ref} data-item={e.ref} className="grid gap-2 py-3 @2xl:grid-cols-[10rem_minmax(0,1fr)_11rem_10rem] @2xl:gap-3">
        <div className="min-w-0"><p className="font-medium [overflow-wrap:anywhere]">{e.name}</p><label className="mt-1 flex items-center gap-1.5 text-xs text-ink-2"><Checkbox data-action="context.sheet.right" checked={x.certified ?? ok} disabled={!text.trim()} label={`${e.name}: this is right`} onChange={(certified) => put(e.ref, { certified })} />This is right</label></div>
        <Textarea data-action="context.sheet.body" aria-label={`What ${e.name} means`} rows={2} disabled={e.fixed} placeholder="What it means" value={text} onChange={(k) => put(e.ref, { body: k.target.value })} />
        <Input data-action="context.sheet.also" aria-label={`Other names for ${e.name}`} placeholder="Other names" value={x.also ?? (e.also ?? []).join(', ')} onChange={(k) => put(e.ref, { also: k.target.value })} />
        <Select data-action="context.sheet.owner" aria-label={`Who looks after ${e.name}`} placeholder="Looked after by" value={x.owner !== undefined ? x.owner : e.owner?.id ?? null} options={members.filter((m) => m.role !== 'guest').map((m) => ({ value: m.user_id, label: m.name }))} onChange={(owner) => put(e.ref, { owner })} />
        {wrong?.ref === e.ref && <p role="alert" className="text-danger @2xl:col-span-4">{wrong.message}</p>}</li> })}</ul>
      {l.length > most && <Button data-action="context.sheet.more" onClick={() => setMost(most + STEP)}>Show {num(Math.min(STEP, l.length - most))} more</Button>}{!l.length && <p className="text-ink-3">Nothing goes by that name.</p>}</div></Dialog>
}
