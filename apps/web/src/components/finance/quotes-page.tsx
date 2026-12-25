'use client'
import { ReceiptText } from 'lucide-react'
import { useState } from 'react'
import { compactMoney } from '@/lib/format'
import { PageFrame } from '@/components/ui'
import { Gate, Stats, useAgg, useBase } from '@/components/business'
import { PaperTabs } from '@/components/agreements/hub'
import { DocumentTable } from './document-table'
import { NewDocument } from './new-document'

function Quotes() {
  const base = useBase(); const [add, setAdd] = useState(false); const q = useAgg('documents', 'subtotal_base', 'status', { field: 'kind', op: 'eq', value: 'quote' }); const by = new Map(q.data ?? []); const sum = (...s: string[]) => compactMoney(s.reduce((a, x) => a + (by.get(x) ?? 0), 0), base)
  const won = (by.get('accepted') ?? 0) + (by.get('closed') ?? 0), lost = by.get('declined') ?? 0
  return <PageFrame title="Quotes" icon={ReceiptText} tabs={<PaperTabs />}>{!q.error && <Stats className="mb-5" loading={q.isPending} items={[{ label: 'In preparation', value: sum('draft', 'pending_approval', 'approved') }, { label: 'Waiting for an answer', value: sum('sent', 'viewed') }, { label: 'Accepted', value: sum('accepted', 'closed') }, { label: 'Won by value', value: won + lost ? `${Math.round((won / (won + lost)) * 100)}%` : '–', note: 'Of accepted and declined' }]} />}<DocumentTable kind="quote" onNew={() => setAdd(true)} /><NewDocument kind="quote" open={add} onOpenChange={setAdd} /></PageFrame>
}
export function QuotesPage() { return <Gate module="finance" title="Quotes"><Quotes /></Gate> }
