'use client'
import { useRouter } from 'next/navigation'
import { Plus } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api, ApiError, type Row } from '@/lib/api'
import { useAction, useList } from '@/lib/data'
import { kindInfo, type Kind } from '@/lib/documents'
import { Button, Dialog, FormField, Input, Menu, Select } from '@/components/ui'
import { FieldInput, RefPicker } from '@/components/records'

export type DocDefaults = Record<string, any> & { _labels?: Record<string, string> } // eslint-disable-line @typescript-eslint/no-explicit-any
/** Asks only for who it is for; everything else has a sensible default and is edited on the document itself. */
export function NewDocument({ kind, open, onOpenChange, defaults = {}, onMade }: { /** Does something else than open the new document. */ onMade?: (d: Row) => void; kind: Kind; open: boolean; onOpenChange: (v: boolean) => void; defaults?: DocDefaults }) {
  const info = kindInfo(kind); const router = useRouter(); const [v, setV] = useState<DocDefaults>({}); const [tpl, setTpl] = useState<string | null>(null)
  const templates = useList('templates', { filter: { field: 'kind', op: 'eq', value: 'document' }, limit: 200 }, open); const usable = (templates.data?.data ?? []).filter((t) => !t.content?.kind || t.content.kind === kind)
  const make = useAction(async () => { const { _labels, ...b } = v; const t = usable.find((x) => x.id === tpl)?.content as Row | undefined; const clean = Object.fromEntries(Object.entries({ ...(t && { intro: t.intro, terms: t.terms, discount_pct: t.discount_pct }), ...b, kind }).filter(([, x]) => x !== null && x !== undefined && x !== '')); const d = await api.post<Row>('/r/documents', clean); if (Array.isArray(t?.lines) && t.lines.length) await api.put(`/documents/${d.id}/lines`, t.lines); return d }, ['documents'], true)
  useEffect(() => { if (open) { setV({ ...defaults }); setTpl(null); make.reset() } }, [open, kind]) // eslint-disable-line react-hooks/exhaustive-deps
  const err = make.error instanceof ApiError ? make.error : null; const set = (p: DocDefaults) => setV((s) => ({ ...s, ...p, _labels: { ...s._labels, ...p._labels } })); const submit = () => { if (!make.isPending) make.mutate(undefined, { onSuccess: (d) => { onOpenChange(false); if (onMade) onMade(d); else router.push(`/documents/${d.id}`) } }) }
  return <Dialog data-action="finance.new-document.new" open={open} onOpenChange={onOpenChange} title={`New ${info.one}`} footer={<><Button data-action="finance.new-document.cancel" onClick={() => onOpenChange(false)}>Cancel</Button><Button data-action="finance.new-document.create" variant="primary" loading={make.isPending} onClick={submit}>Create {info.one}</Button></>}>
    <form className="grid gap-3 sm:grid-cols-2" onSubmit={(e) => { e.preventDefault(); submit() }}>{make.error && !['company_id', 'project_id', 'currency', 'title'].includes(err?.field ?? '') && <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger sm:col-span-2">{make.error.message}</p>}
      <FormField className="sm:col-span-2" label={info.purchase ? 'Supplier' : 'Client'} error={err?.field === 'company_id' ? err.message : undefined}>{(p) => <RefPicker data-action="finance.new-document.supplier" {...p} resource="companies" filter={info.purchase ? { field: 'kind', op: 'in', value: ['supplier', 'partner'] } : undefined} value={v.company_id} label={v._labels?.company_id} onChange={(id, r) => set({ company_id: id, contact_id: null, currency: r?.currency || v.currency, _labels: r ? { company_id: r.name } : {} })} />}</FormField>
      <FormField className="sm:col-span-2" label="Title" error={err?.field === 'title' ? err.message : undefined}>{(p) => <Input data-action="finance.new-document.title" {...p} value={v.title ?? ''} placeholder={info.purchase ? 'What you are buying' : 'What it is for'} onChange={(e) => set({ title: e.target.value })} />}</FormField>
      <FormField label="Project" error={err?.field === 'project_id' ? err.message : undefined}>{(p) => <RefPicker data-action="finance.new-document.project" {...p} resource="projects" filter={v.company_id && !info.purchase ? { field: 'company_id', op: 'eq', value: v.company_id } : undefined} value={v.project_id} label={v._labels?.project_id} onChange={(id, r) => set({ project_id: id, _labels: r ? { project_id: r.name } : {} })} />}</FormField>
      <FormField label="Currency" hint={v.currency ? undefined : 'Uses the client’s currency'} error={err?.field === 'currency' ? err.message : undefined}>{(p) => <FieldInput {...p} field={{ name: 'currency', type: 'text', required: false, readonly: false }} value={v.currency} onChange={(x) => set({ currency: x })} />}</FormField>
      {usable.length > 0 && <FormField className="sm:col-span-2" label="Start from">{(p) => <Select data-action="finance.new-document.start-from" {...p} clearable placeholder="Blank document" value={tpl} onChange={setTpl} options={usable.map((t) => ({ value: t.id, label: t.name, hint: t.category ?? undefined }))} />}</FormField>}<button data-action="finance.new-document.submit" type="submit" className="hidden" /></form></Dialog>
}
NewDocument.Buttons = function Buttons({ kinds, onPick }: { kinds: Kind[]; onPick: (k: Kind) => void }) {
  if (kinds.length === 1) return <Button data-action="finance.new-document.new-2" variant="primary" icon={Plus} className="ml-auto" onClick={() => onPick(kinds[0]!)}>New {kindInfo(kinds[0]!).one}</Button>
  return <Menu align="end" trigger={<Button data-action="finance.new-document.new-document" variant="primary" icon={Plus} className="ml-auto">New document</Button>} items={kinds.map((k) => ({ act: 'finance.new-document.new-3', label: `New ${kindInfo(k).one}`, onSelect: () => onPick(k) }))} />
}
