'use client'
import { useQuery } from '@tanstack/react-query'
import { AlertTriangle, Download, FileUp } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useRef, useState } from 'react'
import { toast } from 'sonner'
import { api, type Row } from '@/lib/api'
import { useAction, useMe } from '@/lib/data'
import { kindInfo } from '@/lib/documents'
import { Button, Dialog, FormField, Input, Select } from '@/components/ui'
import { Rows, Section } from '@/components/business'
import { docName } from './document-table'
import { saveFile } from './paper-preview'

type State = { ready: boolean; numbered: boolean; problems: { at: string; text: string }[]; no_tax: boolean; zero_tax: string | null; zero_tax_text: string | null; suggested: string | null; to: string | null }
const WHY = [{ value: 'reverse_charge', label: 'The client owes the tax', hint: 'Reverse charge' }, { value: 'exempt', label: 'Exempt from tax' }, { value: 'export', label: 'Export of goods' }, { value: 'zero_rate', label: 'Taxed at 0 %' }, { value: 'outside', label: 'Not subject to tax' }]
export const hasEInvoice = (kind: string) => ['invoice', 'prepayment_invoice', 'credit_note'].includes(kind)
const key = (id: string) => ['documents', 'e-invoice', id]

/** Whether the client's program would take it, and what to put right where. The same on the invoice and before sending. */
export function EInvoiceState({ doc, canEdit }: { doc: Row; canEdit: boolean }) {
  const q = useQuery({ queryKey: key(doc.id), queryFn: () => api.get<State>(`/documents/${doc.id}/e-invoice`) }), v = q.data, role = useMe().data?.role, save = useAction((b: { zero_tax: string | null; zero_tax_text: string | null }) => api.put<State>(`/documents/${doc.id}/e-invoice`, b), ['documents'])
  const [text, setText] = useState<string | null>(null)
  if (q.error) return <p className="text-sm text-ink-3">{q.error.message}</p>; if (!v) return <Rows n={1} />
  const at = (p: string) => (p.startsWith('seller') ? (role === 'owner' || role === 'admin' ? { href: '/settings/company', label: 'Your details' } : null) : p.startsWith('buyer') && doc.company_id ? { href: `/companies/${doc.company_id}`, label: 'Open the client' } : null)
  return <div className="grid gap-3 text-sm">
    {v.no_tax && <FormField label="Why there is no tax on it" hint={!v.zero_tax && v.suggested ? `Often “${WHY.find((w) => w.value === v.suggested)?.label}” for this client. Ask your accountant if you aren’t sure.` : 'Kept for the next invoice to this client'}>{(p) => <Select data-action="finance.e-invoice.why-no-tax" {...p} disabled={!canEdit} value={v.zero_tax} placeholder="Choose" options={WHY} onChange={(z) => save.mutate({ zero_tax: z, zero_tax_text: z === v.zero_tax ? v.zero_tax_text : null })} />}</FormField>}
    {v.no_tax && v.zero_tax && !['zero_rate'].includes(v.zero_tax) && <FormField label="Wording" hint={v.zero_tax === 'exempt' ? 'As the law of your country names it' : 'Only if the usual one doesn’t fit'}>{(p) => <Input data-action="finance.e-invoice.wording" {...p} disabled={!canEdit} maxLength={300} value={text ?? v.zero_tax_text ?? ''} onChange={(e) => setText(e.target.value)} onBlur={() => { if (text !== null && text.trim() !== (v.zero_tax_text ?? '')) save.mutate({ zero_tax: v.zero_tax, zero_tax_text: text.trim() || null }); setText(null) }} />}</FormField>}
    {!!v.problems.length && <ul className="grid gap-1.5">{v.problems.map((p) => { const to = at(p.at); return <li key={p.at + p.text} data-item={p.at} className="flex items-start gap-2"><AlertTriangle aria-hidden className="mt-0.5 size-4 shrink-0 text-warn" /><span className="min-w-0 flex-1">{p.text}{to && <> <Link data-action="finance.e-invoice.put-right" className="link whitespace-nowrap" href={to.href}>{to.label}</Link></>}</span></li> })}</ul>}
    {v.ready && <p className="text-ink-2">{v.numbered ? 'Complete' : 'Complete. The file is made when you send it.'}{v.to && <> · goes to <span className="font-mono text-xs">{v.to}</span></>}</p>}
  </div>
}
/** Quiet for clients who don't get them: one line, until somebody asks. */
export function EInvoiceCard({ doc, canEdit, wanted }: { doc: Row; canEdit: boolean; wanted: boolean }) {
  const [open, setOpen] = useState(wanted), v = useQuery({ queryKey: key(doc.id), queryFn: () => api.get<State>(`/documents/${doc.id}/e-invoice`) }).data, get = useAction(() => saveFile(`/documents/${doc.id}/file?format=xml&download=1`))
  return <Section title="Electronic invoice" actions={v?.ready && v.numbered ? <Button data-action="finance.e-invoice.download" size="sm" icon={Download} loading={get.isPending} onClick={() => get.mutate(undefined)}>Download</Button> : undefined}><div className="card p-3">{open || v?.ready ? <EInvoiceState doc={doc} canEdit={canEdit} /> : <Button data-action="finance.e-invoice.see-missing" variant="link" size="sm" onClick={() => setOpen(true)}>See what it still needs</Button>}</div></Section>
}

const read = (f: File) => new Promise<string>((ok, no) => { const r = new FileReader(); r.onload = () => ok(String(r.result).split(',')[1] ?? ''); r.onerror = () => no(new Error('This file can’t be read')); r.readAsDataURL(f) })
/** A supplier's file becomes a draft bill at once. What a person has to look at is said before the bill opens. */
export function TakeEInvoice() {
  const router = useRouter(), input = useRef<HTMLInputElement>(null), [done, setDone] = useState<{ document: Row; notes: string[] } | null>(null)
  const take = useAction(async (f: File) => api.post<{ document: Row; notes: string[] }>('/bills/from-e-invoice', { name: f.name, data: await read(f) }), ['documents', 'companies', 'files']), open = (d: Row) => router.push(`/documents/${d.id}`)
  return <><input data-action="finance.e-invoice.file" ref={input} type="file" hidden aria-label="Electronic invoice of a supplier" accept=".xml,.pdf,application/xml,text/xml,application/pdf" onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) take.mutate(f, { onSuccess: (r) => { if (r.notes.length) setDone(r); else { toast.success('The bill is ready to check'); open(r.document) } } }) }} />
    <Button data-action="finance.e-invoice.take-in" icon={FileUp} loading={take.isPending} onClick={() => input.current?.click()}>Read an e-invoice</Button>
    {done && <Dialog data-action="finance.e-invoice.notes" open onOpenChange={(o) => !o && setDone(null)} title={`${kindInfo('bill').one[0]!.toUpperCase()}${kindInfo('bill').one.slice(1)} ${docName(done.document)} is ready to check`} footer={<Button data-action="finance.e-invoice.open-bill" variant="primary" onClick={() => open(done.document)}>Open the bill</Button>}><ul className="grid gap-2 text-sm">{done.notes.map((n) => <li key={n} role={n.startsWith('Careful') ? 'alert' : undefined} className={n.startsWith('Careful') ? 'rounded-md bg-danger-soft px-3 py-2 text-danger' : 'text-ink-2'}>{n}</li>)}</ul></Dialog>}</>
}
