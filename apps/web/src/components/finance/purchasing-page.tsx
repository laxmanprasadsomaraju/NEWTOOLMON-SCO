'use client'
import { ShoppingCart } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import type { Kind } from '@/lib/documents'
import { compactMoney } from '@/lib/format'
import { PageFrame, Tabs } from '@/components/ui'
import { RecordTable } from '@/components/records'
import { Gate, Stats, useAgg, useBase, useFinance, useParam } from '@/components/business'
import { COMPANY_FIELDS } from '@/components/crm/companies-page'
import { DocumentTable } from './document-table'
import { TakeEInvoice } from './e-invoice'
import { NewDocument } from './new-document'

function Purchasing() {
  const [t, setTab] = useParam('tab', 'purchase_order'); const tab = ['purchase_order', 'bill', 'suppliers'].includes(t) ? t : 'purchase_order'; const router = useRouter(); const base = useBase(), fin = useFinance(); const [add, setAdd] = useState<Kind | null>(null)
  const bills = useAgg('documents', 'balance_base', 'status', { and: [{ field: 'kind', op: 'eq', value: 'bill' }, { field: 'status', op: 'in', value: ['approved', 'received', 'partially_paid', 'overdue'] }] }), orders = useAgg('documents', 'total_base', 'status', { and: [{ field: 'kind', op: 'eq', value: 'purchase_order' }, { field: 'status', op: 'in', value: ['approved', 'sent', 'viewed', 'accepted'] }] })
  const sum = (q: { data?: [string, number][] }) => (q.data ?? []).reduce((s, [, v]) => s + v, 0), late = (bills.data ?? []).find(([k]) => k === 'overdue')?.[1] ?? 0
  return <PageFrame title="Purchasing" icon={ShoppingCart} actions={fin.edit && tab === 'bill' ? <TakeEInvoice /> : undefined}>{!bills.error && <Stats className="mb-5" loading={bills.isPending || orders.isPending} items={[{ label: 'To pay', value: compactMoney(sum(bills), base) }, { label: 'Overdue', value: compactMoney(late, base), tone: late > 0 ? 'danger' : undefined }, { label: 'On order', value: compactMoney(sum(orders), base), note: 'Not received yet' }]} />}
    <Tabs data-action="finance.purchasing-page.tabs" className="mb-4" value={tab} onChange={setTab} tabs={[{ value: 'purchase_order', label: 'Purchase orders' }, { value: 'bill', label: 'Bills' }, { value: 'suppliers', label: 'Suppliers' }]} />
    {tab === 'suppliers' ? <RecordTable resource="companies" noun="supplier" filter={{ field: 'kind', op: 'in', value: ['supplier', 'partner'] }} defaults={{ kind: 'supplier' }} formFields={COMPANY_FIELDS} columns={['name', 'email', 'phone', { key: 'payment_terms_days', label: 'Terms, days' }, 'currency', 'tags']} onOpen={(r) => router.push(`/companies/${r.id}`)} empty={{ title: 'No suppliers yet', body: 'Add the companies you buy from.' }} /> : <DocumentTable kind={tab as Kind} onNew={() => setAdd(tab as Kind)} />}
    {add && <NewDocument kind={add} open onOpenChange={() => setAdd(null)} />}</PageFrame>
}
export function PurchasingPage() { return <Gate module="finance" title="Purchasing"><Purchasing /></Gate> }
