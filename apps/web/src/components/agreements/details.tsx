'use client'
import { Plus } from 'lucide-react'
import { useState } from 'react'
import { customKeys } from '@/lib/agreements/content'
import { countries, languages } from '@/lib/agreements/places'
import { DOCUMENT_TYPES } from '@/lib/agreements/status'
import type { Agreement } from '@/lib/agreements/types'
import type { JSONContent } from '@tiptap/react'
import type { Filter } from '@/lib/api'
import { useCan, useList, useSave } from '@/lib/data'
import { human } from '@/lib/format'
import { Button, Checkbox, FormField, Input, Select } from '@/components/ui'
import { NewDocument } from '@/components/finance/new-document'
import { useOpen } from '@/components/shell/panes'
import { InlineFields } from '@/components/inline-fields'
import { SaveInput } from '@/components/inline-fields'
import { labelOf } from './doc-area'

/** Country with an optional region behind it, kept as DE or US-NY. */
export function Law({ value, onChange, disabled }: { value?: string | null; onChange: (v: string | null) => void; disabled?: boolean }) {
  const [land, region = ''] = (value ?? '').split('-')
  return <div className="grid gap-3 sm:grid-cols-[1fr_120px]"><FormField label="Governing law" hint="Used to check local rules">{(p) => <Select data-action="agreements.details.governing-law" {...p} disabled={disabled} clearable placeholder="Not set" value={land || null} onChange={(v) => onChange(v)} options={countries()} />}</FormField>{land && <FormField label="State or region" hint="NY, CA">{(p) => <Input data-action="agreements.details.state-or-region" {...p} disabled={disabled} key={value} data-item={value} defaultValue={region} maxLength={3} onBlur={(e) => { const r = e.target.value.trim().toUpperCase(); if (r !== region) onChange(r ? `${land}-${r}` : land!) }} />}</FormField>}</div>
}
/** The blanks of the text itself, filled in once for everyone. */
export function Blanks({ content, variables, onChange, editable }: { content?: JSONContent | null; variables: Record<string, unknown>; onChange: (v: Record<string, unknown>) => void; editable: boolean }) {
  const keys = customKeys(content); if (!keys.length) return null
  return <section aria-label="Fill in"><h3 className="mb-2 text-sm">Fill in</h3><div className="grid gap-3">{keys.map((k) => <FormField key={k} data-item={k} label={labelOf(k)}>{(p) => <Input data-action="agreements.details.value" {...p} data-blank={k} disabled={!editable} value={String(variables[k] ?? '')} onChange={(e) => onChange({ ...variables, [k]: e.target.value })} />}</FormField>)}</div></section>
}
/** What the agreement is, who it belongs to and what it is linked to. Saved field by field. */
export function Details({ a, editable }: { a: Agreement; editable: boolean }) {
  const can = useCan(), open = useOpen(), [quote, setQuote] = useState(false), save = useSave('agreements'), set = (p: object) => save.mutate({ id: a.id, ...p }), admin = can('admin'), providers = useList('signing_providers', { filter: { field: 'status', op: 'eq', value: 'ok' } }, admin).data?.data ?? []
  const of: Filter | undefined = a.company_id ? { field: 'company_id', op: 'eq', value: a.company_id } : undefined, r = (a.reminders ?? {}) as Record<string, number | undefined>, kick = (a.kickoff ?? {}) as Record<string, unknown>, levels = [...new Set(providers.flatMap((p) => (p.levels ?? []) as string[]))]
  return <div className="grid gap-5"><InlineFields resource="agreements" row={a} className="sm:grid-cols-1" readOnly={editable ? [] : ['title', 'kind', 'document_id', 'expires_at']} filters={{ contact_id: of, deal_id: of, project_id: of, document_id: { and: [{ field: 'kind', op: 'in', value: ['quote', 'order', 'contract'] }, ...(of ? [of] : [])] } }}
      fields={['title', ['kind', 'Type'], ...(can('crm') ? ([['company_id', 'Client'], ['contact_id', 'Contact'], ['deal_id', 'Deal']] as [string, string][]) : []), ...(can('projects') ? ([['project_id', 'Project']] as [string, string][]) : []), ...(can('finance') ? ([['document_id', 'Quote it includes']] as [string, string][]) : []), ['expires_at', 'Sign by']]} />
    {editable && !a.document_id && can('finance', true) && <><Button data-action="agreements.details.new-quote" icon={Plus} className="justify-self-start" onClick={() => setQuote(true)}>Make a quote for this</Button><NewDocument kind="quote" open={quote} onOpenChange={setQuote} defaults={{ company_id: a.company_id, project_id: a.project_id, title: a.title, _labels: a._labels }} onMade={(d) => { set({ document_id: d.id, ...(!a.company_id && d.company_id && { company_id: d.company_id }) }); open.beside(`/documents/${d.id}`, a.title) }} /></>}
    <section aria-label="Rules" className="grid gap-3"><h3 className="text-sm">Rules</h3><FormField label="Kind of document" hint="Some kinds have rules of their own">{(p) => <Select data-action="agreements.details.kind-of-document" {...p} disabled={!editable} value={a.document_type} onChange={(document_type) => document_type && set({ document_type })} options={DOCUMENT_TYPES.map((x) => ({ value: x, label: x === 'nda' ? 'NDA' : human(x) }))} />}</FormField><Law disabled={!editable} value={a.governing_law} onChange={(governing_law) => set({ governing_law })} />
      <FormField label="Language" hint="Of the document, the emails and the signing page">{(p) => <Select data-action="agreements.details.language" {...p} disabled={!editable} value={a.language} onChange={(language) => language && set({ language })} options={languages()} />}</FormField>
      {(levels.length > 0 || a.signature_level !== 'simple') && <FormField label="Signature" hint={a.signature_level === 'simple' ? 'Keystead signs and seals it' : 'People sign with the provider you connected'}>{(p) => <Select data-action="agreements.details.signature" {...p} disabled={!editable || !admin} value={a.signature_level} onChange={(signature_level) => signature_level && set({ signature_level, provider_id: signature_level === 'simple' ? null : providers.find((x) => (x.levels ?? []).includes(signature_level))?.id })} options={[{ value: 'simple', label: 'Simple' }, ...levels.map((l) => ({ value: l, label: `${human(l)}, by ${providers.find((x) => (x.levels ?? []).includes(l))?.name}` }))]} />}</FormField>}</section>
    <section aria-label="Term" className="grid gap-3"><h3 className="text-sm">How long it runs</h3><InlineFields resource="agreements" row={a} className="sm:grid-cols-2" fields={[['effective_date', 'Starts'], ['end_date', 'Ends'], ['notice_days', 'Notice, days'], ['auto_renew', 'Renews by itself'], ...(a.auto_renew ? ([['renewal_months', 'Renews for, months']] as [string, string][]) : [])]} /></section>
    <section aria-label="Reminders" className="grid gap-3"><h3 className="text-sm">Reminders</h3><div className="grid grid-cols-3 gap-3">{([['first_days', 'First after, days'], ['every_days', 'Then every, days'], ['max', 'At most']] as const).map(([k, l]) => <FormField key={k} data-item={k} label={l}>{(p) => <SaveInput data-action="agreements.details.reminders" {...p} type="number" min={k === 'max' ? 0 : 1} value={r[k] ?? { first_days: 3, every_days: 3, max: 3 }[k]} onSave={(v) => set({ reminders: { first_days: 3, every_days: 3, max: 3, ...r, [k]: Number(v) } })} />}</FormField>)}</div></section>
    <section aria-label="After signing" className="grid gap-3"><h3 className="text-sm">After everyone has signed</h3>{a.document_id && <label className="flex items-center gap-2 text-sm"><Checkbox data-action="agreements.details.create-the-project-from-the-quote" label="Create the project from the quote" checked={kick.create_project === true} onChange={(v) => set({ kickoff: { ...kick, create_project: v, with_tasks: kick.with_tasks ?? true } })} />Create the project from the quote</label>}<InlineFields resource="agreements" row={a} className="sm:grid-cols-1" readOnly={!editable} fields={[['redirect_url', 'Link to continue to']]} /></section>
    <section aria-label="Who sees it" className="grid gap-3"><h3 className="text-sm">Who sees it</h3><InlineFields resource="agreements" row={a} className="sm:grid-cols-1" fields={[['owner_id', 'Owner'], ['collaborator_ids', 'Also working on it'], 'visibility', 'tags']} /></section></div>
}
