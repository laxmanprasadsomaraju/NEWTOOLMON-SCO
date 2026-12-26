'use client'
import { Receipt } from 'lucide-react'
import { useState } from 'react'
import { KINDS, type Kind } from '@/lib/documents'
import { compactMoney, iso } from '@/lib/format'
import { Button, PageFrame, Tabs } from '@/components/ui'
import { Gate, Stats, useAgg, useBase, useFinance, useParam } from '@/components/business'
import { ClientOrders } from './client-orders'
import { ChaseList } from './chase'
import { Designs } from './designs-page'
import { DocumentTable } from './document-table'
import { FromWork, Unbilled, type WorkTarget } from './from-work'
import { NewDocument } from './new-document'
import { ReadyList } from './ready'
import { RecurringTable } from './recurring'

const SALES = { field: 'kind', op: 'in', value: ['invoice', 'prepayment_invoice'] }, OPEN = { field: 'status', op: 'in', value: ['sent', 'viewed', 'partially_paid', 'overdue'] }
function Receivables() {
  const base = useBase(); const due = useAgg('documents', 'balance_base', 'status', { and: [SALES, OPEN] }), credit = useAgg('documents', 'balance_base', 'status', { and: [{ field: 'kind', op: 'eq', value: 'credit_note' }, OPEN] }), draft = useAgg('documents', 'total_base', 'status', { and: [SALES, { field: 'status', op: 'in', value: ['draft', 'pending_approval', 'approved'] }] }); const billed = useAgg('documents', 'subtotal_base', 'kind', { and: [{ field: 'kind', op: 'in', value: ['invoice', 'prepayment_invoice', 'credit_note'] }, { field: 'status', op: 'not_in', value: ['draft', 'pending_approval', 'approved', 'void'] }, { field: 'issue_date', op: 'gte', value: iso(new Date(new Date().getFullYear(), new Date().getMonth(), 1)) }] })
  if (due.error) return null; const sum = (q: { data?: [string, number][] }) => (q.data ?? []).reduce((s, [, v]) => s + v, 0); const late = (due.data ?? []).find(([k]) => k === 'overdue')?.[1] ?? 0; const m = (v: number) => compactMoney(v, base)
  return <Stats className="mb-5" loading={due.isPending || draft.isPending || billed.isPending} items={[{ label: 'Outstanding', value: m(sum(due)) }, { label: 'Overdue', value: m(late), tone: late > 0 ? 'danger' : undefined }, { label: 'Not sent yet', value: m(sum(draft)) }, sum(credit) !== 0 && { label: 'Unused credit', value: m(sum(credit)) }, { label: 'Invoiced this month', value: m(sum(billed)), note: 'Excl. tax' }]} />
}
const TABS = ['invoice', 'prepayment_invoice', 'credit_note', 'orders', 'order', 'contract', 'unbilled', 'chase', 'recurring', 'designs']
function Invoices() {
  const [t, setTab] = useParam('tab', 'invoice'); const tab = TABS.includes(t) ? t : 'invoice'; const fin = useFinance(); const [add, setAdd] = useState<Kind | null>(null); const [work, setWork] = useState<WorkTarget | true | null>(null); const isKind = tab in KINDS
  return <PageFrame title="Invoices" icon={Receipt} actions={fin.edit && <Button data-action="finance.invoices-page.invoice-from-work" onClick={() => setWork(true)}>Invoice from work</Button>}><Receivables /><Tabs data-action="finance.invoices-page.tabs" className="mb-4" value={tab} onChange={setTab} tabs={[{ value: 'invoice', label: 'Invoices' }, { value: 'unbilled', label: 'Ready to invoice' }, { value: 'chase', label: 'To send and to chase' }, { value: 'prepayment_invoice', label: 'Prepayments' }, { value: 'credit_note', label: 'Credit notes' }, { value: 'orders', label: 'Client orders' }, { value: 'order', label: 'Order confirmations' }, { value: 'contract', label: 'Contracts' }, { value: 'recurring', label: 'Recurring' }, { value: 'designs', label: 'Designs' }]} />
    {isKind ? <DocumentTable kind={tab as Kind} onNew={tab === 'credit_note' || tab === 'prepayment_invoice' ? undefined : () => setAdd(tab as Kind)} /> : tab === 'unbilled' ? <><ReadyList /><details className="mt-6"><summary data-action="finance.invoices-page.several" className="cursor-pointer text-sm text-ink-2">Bill several projects of a client on one invoice, also with hours that aren’t approved</summary><div className="mt-3"><Unbilled onPick={setWork} /></div></details></> : tab === 'orders' ? <ClientOrders /> : tab === 'chase' ? <ChaseList /> : tab === 'designs' ? <Designs /> : <RecurringTable canEdit={fin.edit} />}
    {add && <NewDocument kind={add} open onOpenChange={() => setAdd(null)} />}<FromWork open={!!work} project={work && work !== true ? work : undefined} onOpenChange={() => setWork(null)} /></PageFrame>
}
export function InvoicesPage() { return <Gate module="finance" title="Invoices"><Invoices /></Gate> }
