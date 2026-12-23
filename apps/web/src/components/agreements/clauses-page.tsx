'use client'
import type { JSONContent } from '@tiptap/react'
import { Lock, Pilcrow } from 'lucide-react'
import { useState } from 'react'
import type { Row } from '@/lib/api'
import { useCan, useRemove, useSave } from '@/lib/data'
import { RichEditor } from '@/components/editor'
import { Button, Checkbox, Dialog, FormField, Input, PageFrame } from '@/components/ui'
import { RecordTable } from '@/components/records'
import { Gate, useManages } from '@/components/business'
import { CRUMB } from './templates-page'

function List() {
  const can = useCan()('agreements', true), [edit, setEdit] = useState<Row | 'new' | null>(null)
  return <PageFrame title="Clauses" icon={Pilcrow} crumbs={[CRUMB]}><RecordTable resource="clauses" noun="clause" canCreate={can} onCreate={() => setEdit('new')} onOpen={setEdit} sort="category,name" columns={[{ key: 'name', render: (r) => <span className="flex min-w-0 items-center gap-1.5">{r.locked && <Lock className="size-3.5 shrink-0 text-ink-3" aria-label="Locked" />}<span className="truncate">{r.name}</span></span> }, 'category', { key: 'content_text', label: 'Text' }]} empty={{ title: 'No clauses yet', body: 'Keep wording you use often here, and insert it into any agreement or template.' }} />{edit && <Clause c={edit === 'new' ? null : edit} onClose={() => setEdit(null)} />}</PageFrame>
}
function Clause({ c, onClose }: { c: Row | null; onClose: () => void }) {
  const can = useCan()('agreements', true), manages = useManages(), ok = can && (!c?.locked || manages), save = useSave('clauses', true), del = useRemove('clauses'), [name, setName] = useState(c?.name ?? ''), [category, setCategory] = useState(c?.category ?? ''), [content, setContent] = useState<JSONContent | null>(c?.content ?? null), [locked, setLocked] = useState(!!c?.locked)
  return <Dialog data-action="agreements.clauses-page.edit-clause" open onOpenChange={(o) => !o && onClose()} size="lg" title={c ? (ok ? 'Edit clause' : c.name) : 'New clause'} footer={ok ? <>{c && <Button data-action="agreements.clauses-page.delete" variant="ghost" className="mr-auto text-danger" loading={del.isPending} onClick={() => del.mutate(c.id, { onSuccess: onClose })}>Delete</Button>}<Button data-action="agreements.clauses-page.cancel" onClick={onClose}>Cancel</Button><Button data-action="agreements.clauses-page.save" variant="primary" disabled={!name.trim()} loading={save.isPending} onClick={() => save.mutate({ ...(c && { id: c.id }), name: name.trim(), category: category.trim() || null, content, ...(manages && { locked }) }, { onSuccess: onClose })}>Save</Button></> : <Button data-action="agreements.clauses-page.close" onClick={onClose}>Close</Button>}>
    <div className="grid gap-3 sm:grid-cols-2">{save.error && <p role="alert" className="text-sm text-danger sm:col-span-2">{save.error.message}</p>}{!ok && <p className="text-sm text-ink-2 sm:col-span-2">{c?.locked ? 'This wording is locked. A manager can change it.' : 'You can read clauses but not change them.'}</p>}<FormField label="Name" required>{(p) => <Input data-action="agreements.clauses-page.name" {...p} disabled={!ok} value={name} onChange={(e) => setName(e.target.value)} />}</FormField><FormField label="Category">{(p) => <Input data-action="agreements.clauses-page.category" {...p} disabled={!ok} value={category} onChange={(e) => setCategory(e.target.value)} />}</FormField><div className="rounded-lg border border-line p-3 sm:col-span-2"><RichEditor value={content} onChange={setContent} editable={ok} mentions={false} label="Clause text" /></div>{manages && <label className="flex items-center gap-2 text-sm sm:col-span-2"><Checkbox data-action="agreements.clauses-page.locked" label="Locked" checked={locked} onChange={setLocked} />Locked: only managers change this wording</label>}</div></Dialog>
}
export function ClausesPage() { return <Gate module="agreements" title="Clauses"><List /></Gate> }
