'use client'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import type { Filter, Row } from '@/lib/api'
import { kindInfo, type Kind } from '@/lib/documents'
import { cn, date, human, iso, money, STATUS } from '@/lib/format'
import { Select, StatusPill } from '@/components/ui'
import { RecordTable, type Col } from '@/components/records'
import { useFinance } from '@/components/business'
import { NewDocument, type DocDefaults } from './new-document'

const STATUSES: Record<string, string[]> = {
  quote: ['draft', 'pending_approval', 'approved', 'sent', 'viewed', 'accepted', 'declined', 'closed', 'void'], order: ['draft', 'pending_approval', 'approved', 'sent', 'viewed', 'accepted', 'declined', 'closed', 'void'], contract: ['draft', 'pending_approval', 'approved', 'sent', 'viewed', 'accepted', 'declined', 'closed', 'void'],
  invoice: ['draft', 'pending_approval', 'approved', 'sent', 'viewed', 'partially_paid', 'paid', 'overdue', 'void'], prepayment_invoice: ['draft', 'pending_approval', 'approved', 'sent', 'viewed', 'partially_paid', 'paid', 'overdue', 'void'], credit_note: ['draft', 'pending_approval', 'approved', 'sent', 'viewed', 'partially_paid', 'paid', 'void'],
  purchase_order: ['draft', 'pending_approval', 'approved', 'sent', 'viewed', 'accepted', 'received', 'declined', 'closed', 'void'], bill: ['draft', 'pending_approval', 'approved', 'received', 'partially_paid', 'paid', 'overdue', 'void'],
}
export const docName = (d: Row | { number?: string | null; title?: string | null; kind: string }) => d.number || d.title || `Draft ${kindInfo(d.kind).one}`
export const docColumns = (kind?: string): (string | Col)[] => [
  { key: 'number', label: 'Number', render: (r) => (r.number ? r.number : <span className="font-normal text-ink-3">Draft</span>) }, ...(kind ? [] : [{ key: 'kind', label: 'Type', render: (r: Row) => human(r.kind) }]), 'title', { key: 'company_id', label: kindInfo(kind ?? 'quote').purchase ? 'Supplier' : 'Company' },
  { key: 'status', render: (r) => <StatusPill status={r.status} /> }, { key: 'issue_date', label: 'Date' }, ...(kind === 'credit_note' ? [] : [{ key: 'due_date', label: kind ? kindInfo(kind).due : 'Due', render: (r: Row) => <span className={cn((r.status === 'overdue' || (r.kind === 'quote' && ['sent', 'viewed'].includes(r.status) && r.due_date < iso(new Date()))) && 'font-medium text-danger')}>{date(r.due_date)}</span> }]),
  { key: 'total', label: 'Total', align: 'right', render: (r) => <span className="text-ink">{money(r.total, r.currency)}</span> }, ...(kind && ['quote', 'order', 'contract', 'purchase_order'].includes(kind) ? [] : [{ key: 'balance', label: 'Balance', align: 'right' as const, render: (r: Row) => (['draft', 'pending_approval', 'approved', 'void', 'quote', 'order', 'contract', 'purchase_order'].some((x) => x === r.status || x === r.kind) ? null : money(r.balance, r.currency)) }]),
]
/** Documents of one kind with a status filter, opening the editor. */
export function DocumentTable({ kind, extra, onNew }: { kind: Kind; extra?: Filter; onNew?: () => void }) {
  const router = useRouter(); const info = kindInfo(kind); const fin = useFinance(); const [status, setStatus] = useState<string | null>(null); const and: Filter[] = [{ field: 'kind', op: 'eq', value: kind }]; if (status) and.push({ field: 'status', op: 'eq', value: status }); if (extra) and.push(extra)
  return <RecordTable key={kind} resource="documents" noun={info.one} canCreate={!!onNew && fin.edit} onCreate={onNew} filter={{ and }} columns={docColumns(kind)} onOpen={(r) => router.push(`/documents/${r.id}`)} toolbar={<Select data-action="finance.document-table.status" aria-label="Status" className="h-7.5 w-40" placeholder="Any status" clearable value={status} onChange={setStatus} options={STATUSES[kind]!.map((s) => ({ value: s, label: human(s), color: STATUS[s] }))} />} empty={{ title: status ? `No ${info.many.toLowerCase()} are ${human(status).toLowerCase()}` : `No ${info.many.toLowerCase()} yet`, body: EMPTY[kind] }} />
}
const EMPTY: Record<Kind, string> = { quote: 'Price the work, send it, and turn it into a project and invoices once accepted.', order: 'Confirmed work, usually created from an accepted quote.', contract: 'Agreements with terms and a period, billed by invoice.', invoice: 'Create one here, from a quote, or from the time already tracked.', prepayment_invoice: 'Ask for part of a quote up front. Open an accepted quote and choose Convert.', credit_note: 'Open an issued invoice and choose Credit to correct it.', purchase_order: 'Order from suppliers. Costs land on the project.', bill: 'Record what suppliers charge you and when it is due.' }
/** Documents linked to a deal, company or project, with the kinds that make sense to start there. */
export function LinkedDocuments({ filter, create, defaults }: { filter: Filter; create: Kind[]; defaults: DocDefaults }) {
  const router = useRouter(); const fin = useFinance(); const [kind, setKind] = useState<Kind | null>(null)
  return <><RecordTable resource="documents" canCreate={false} filter={filter} columns={docColumns()} onOpen={(r) => router.push(`/documents/${r.id}`)} toolbar={fin.edit && <NewDocument.Buttons kinds={create} onPick={setKind} />} empty={{ title: 'No documents yet', body: 'Quotes, invoices and other documents linked here will show up in this list.' }} />{kind && <NewDocument kind={kind} defaults={defaults} open onOpenChange={() => setKind(null)} />}</>
}
