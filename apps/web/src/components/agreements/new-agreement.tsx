'use client'
import { FileText, FileUp, Plus } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { api, ApiError, type Row } from '@/lib/api'
import { useAction, useCan, useList } from '@/lib/data'
import { cn } from '@/lib/format'
import type { Full } from '@/lib/agreements/types'
import { Button, Dialog, FormField, Input, SearchInput, Skeleton } from '@/components/ui'
import { RefPicker } from '@/components/records'

export type Start = { company_id?: string | null; contact_id?: string | null; deal_id?: string | null; project_id?: string | null; document_id?: string | null; title?: string; _labels?: Record<string, string> }
const LINKS = ['company_id', 'contact_id', 'deal_id', 'project_id', 'document_id'] as const
const WHAT = [['template', 'A template', FileText], ['blank', 'An empty page', Plus], ['pdf', 'A PDF you have', FileUp]] as const
/** Asks what to start from and who it is for. Everything else is decided on the agreement itself. */
export function NewAgreement({ open, onOpenChange, start = {}, template }: { open: boolean; onOpenChange: (v: boolean) => void; start?: Start; template?: Row | null }) {
  const router = useRouter(), can = useCan(), [how, setHow] = useState<'template' | 'blank' | 'pdf'>('template'), [tpl, setTpl] = useState<string | null>(null), [q, setQ] = useState(''), [v, setV] = useState<Start>(start), [file, setFile] = useState<File | null>(null), input = useRef<HTMLInputElement>(null)
  const list = useList('agreement_templates', { filter: { field: 'archived', op: 'ne', value: true }, limit: 200, sort: 'category,name' }, open && !template), found = (list.data?.data ?? []).filter((t) => `${t.name} ${t.category ?? ''} ${t.description ?? ''}`.toLowerCase().includes(q.toLowerCase()))
  const go = useAction(async () => {
    const links = Object.fromEntries(LINKS.map((k) => [k, v[k]]).filter(([, x]) => x)), title = v.title?.trim() || undefined
    if (how === 'pdf') { const f = new FormData(); f.set('file', file!); if (title) f.set('title', title); for (const [k, x] of Object.entries(links)) f.set(k as string, String(x)); return (await api.post<Full>('/agreements/upload', f)).agreement }
    if (how === 'blank') return api.post<Row>('/r/agreements', { title: title ?? 'New agreement', ...links }); return (await api.post<Full>('/agreements/from-template', { template_id: template?.id ?? tpl, title, ...links })).agreement
  }, ['agreements'], true)
  useEffect(() => { if (open) { setV(start); setHow('template'); setTpl(null); setFile(null); setQ(''); go.reset() } }, [open]) // eslint-disable-line react-hooks/exhaustive-deps
  const set = (p: Start) => setV((o) => ({ ...o, ...p, _labels: { ...o._labels, ...p._labels } })), ready = template || (how === 'template' ? !!tpl : how === 'pdf' ? !!file : true), err = go.error instanceof ApiError ? go.error : null, submit = () => { if (ready && !go.isPending) go.mutate(undefined, { onSuccess: (a) => { onOpenChange(false); router.push(`/agreements/${a.id}`) } }) }
  return <Dialog open={open} onOpenChange={onOpenChange} size="lg" title={template ? `New from “${template.name}”` : 'New agreement'} footer={<><Button onClick={() => onOpenChange(false)}>Cancel</Button><Button variant="primary" disabled={!ready} loading={go.isPending} onClick={submit}>Create draft</Button></>}>
    <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); submit() }}>{go.error && err?.field !== 'file' && <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger">{go.error.message}</p>}
      {!template && <><div role="radiogroup" aria-label="Start from" className="grid gap-2 sm:grid-cols-3">{WHAT.map(([k, l, I]) => <button key={k} type="button" role="radio" aria-checked={how === k} onClick={() => { setHow(k); if (k === 'pdf' && !file) input.current?.click() }} className={cn('flex h-11 items-center gap-2.5 rounded-lg border px-3 text-left text-sm font-medium hover:bg-hover', how === k ? 'border-accent bg-accent-soft' : 'border-line-strong')}><I className="size-4 shrink-0 text-ink-2" />{l}</button>)}</div>
        <input ref={input} type="file" accept="application/pdf" className="hidden" onChange={(e) => { const f = e.target.files?.[0]; if (f) { setFile(f); setHow('pdf'); if (!v.title) set({ title: f.name.replace(/\.pdf$/i, '') }) } }} />
        {how === 'pdf' && <div onDragOver={(e) => e.preventDefault()} onDrop={(e) => { e.preventDefault(); const f = e.dataTransfer.files[0]; if (f) setFile(f) }} className="flex items-center gap-3 rounded-lg border border-dashed border-line-strong px-4 py-5 text-sm"><FileUp className="size-5 shrink-0 text-ink-3" /><span className="min-w-0 flex-1 truncate">{file ? file.name : 'Drop a PDF here, up to 25 MB'}</span><Button onClick={() => input.current?.click()}>{file ? 'Replace' : 'Choose file'}</Button></div>}{err?.field === 'file' && <p role="alert" className="text-sm text-danger">{err.message}</p>}
        {how === 'template' && <div className="grid gap-2">{(list.data?.total ?? 0) > 6 && <SearchInput value={q} onChange={setQ} placeholder="Search templates" />}{list.isPending ? <Skeleton className="h-40" /> : <div role="radiogroup" aria-label="Template" className="grid max-h-72 gap-2 overflow-y-auto p-0.5 sm:grid-cols-2">{found.map((t) => <button key={t.id} type="button" role="radio" aria-checked={tpl === t.id} onClick={() => setTpl(t.id)} className={cn('grid content-start gap-0.5 rounded-lg border p-3 text-left hover:bg-hover', tpl === t.id ? 'border-accent bg-accent-soft' : 'border-line')}><span className="text-sm font-medium">{t.name}</span><span className="line-clamp-2 text-xs text-ink-2">{t.description}</span></button>)}{!found.length && <p className="text-sm text-ink-2">No template matches.</p>}</div>}</div>}</>}
      <div className="grid gap-3 sm:grid-cols-2"><FormField label="Title" className="sm:col-span-2">{(p) => <Input {...p} value={v.title ?? ''} placeholder={template?.name ?? 'What it is for'} onChange={(e) => set({ title: e.target.value })} />}</FormField>
        {can('crm') && <><FormField label="Client">{(p) => <RefPicker {...p} resource="companies" value={v.company_id} label={v._labels?.company_id} onChange={(company_id, r) => set({ company_id, contact_id: null, _labels: r ? { company_id: r.name } : {} })} />}</FormField><FormField label="Contact" hint="Becomes the person who signs">{(p) => <RefPicker {...p} resource="contacts" filter={v.company_id ? { field: 'company_id', op: 'eq', value: v.company_id } : undefined} value={v.contact_id} label={v._labels?.contact_id} onChange={(contact_id, r) => set({ contact_id, _labels: r ? { contact_id: r.name } : {} })} />}</FormField></>}</div><button type="submit" className="hidden" /></form></Dialog>
}
/** For a page about a company, deal or project. */
export function CreateAgreement({ start, children = 'New agreement', variant }: { start?: Start; children?: ReactNode; variant?: 'primary' }) {
  const can = useCan(), [open, setOpen] = useState(false); if (!can('agreements', true)) return null
  return <><Button icon={Plus} variant={variant} onClick={() => setOpen(true)}>{children}</Button><NewAgreement open={open} onOpenChange={setOpen} start={start} /></>
}
