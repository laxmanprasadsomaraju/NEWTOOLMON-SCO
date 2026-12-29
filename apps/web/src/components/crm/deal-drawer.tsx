'use client'
import { Trash2, X } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useState } from 'react'
import { useCan, useRemove, useRow } from '@/lib/data'
import { cn, money } from '@/lib/format'
import { probability } from '@/lib/pipeline'
import { Confirm, Drawer, ErrorState, IconButton, TabPanel, Tabs } from '@/components/ui'
import { UpdatesThread } from '@/components/updates'
import { Everything } from '@/components/agreements/everything'
import { Connections, EventFeed, FilesPanel, Rows, useBase, useFinance, useFollow, useParam } from '@/components/business'
import { RecordLookups } from '@/components/custom-fields'
import { InlineFields } from '@/components/inline-fields'
import { DocumentsPanel } from '@/components/finance/documents-panel'
import { Emails } from '../mail/emails'
import { Activities } from './activities'
import type { Closing } from './close-deal'
import { useMoveDeal, usePipelines } from './use-pipeline'
import { Score } from './scores'

export function DealDrawer({ id, onClose, onCloseDeal }: { id: string; onClose: () => void; onCloseDeal: (c: Closing) => void }) {
  const q = useRow('deals', id || null); const [, follow] = useParam('deal'); useFollow(id, q.data, follow); const { stages } = usePipelines(); const move = useMoveDeal(); const del = useRemove('deals'); const may = useCan(), can = may('crm', true); const fin = useFinance(); const base = useBase(); const [tab, setTab] = useState('activities'); const [ask, setAsk] = useState(false)
  useEffect(() => setTab('activities'), [id]); const d = q.data; const own = stages.filter((s) => s.pipeline_id === d?.pipeline_id), stage = own.find((s) => s.id === d?.stage_id), at = own.findIndex((x) => x.id === stage?.id)
  const go = (sid: string) => { const s = own.find((x) => x.id === sid); if (!d || !s || s.id === d.stage_id) return; if (s.kind === 'open') move.mutate({ id: d.id, stage_id: s.id }); else onCloseDeal({ deal: d, stage: s }) }
  return <Drawer data-action="crm.deal-drawer.deal" open={!!id} onOpenChange={(v) => !v && onClose()} title={d?.name ?? 'Deal'}>
    <header className="flex items-start gap-1 border-b border-line px-5 py-3"><div className="min-w-0 flex-1"><p className="truncate text-lg font-semibold">{d?.name ?? ' '}</p>{d && <p className="truncate text-sm text-ink-2">{money(d.value, d.currency ?? base)}{stage?.kind === 'open' && ` · ${probability(d, stage)}% likely`}{d.company_id && <> · <Link data-action="crm.deal-drawer.open-companies" className="link" href={`/companies/${d.company_id}`}>{d._labels?.company_id}</Link></>}</p>}</div>{d && <Score kind="deals" row={d} />}{may('crm', 'delete') && d && <IconButton data-action="crm.deal-drawer.delete-deal" label="Delete deal" icon={Trash2} onClick={() => setAsk(true)} />}<IconButton data-action="crm.deal-drawer.close" label="Close" icon={X} onClick={onClose} /></header>
    <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !d ? <Rows /> : <div className="grid grid-cols-1 gap-5">
      <div role="radiogroup" aria-label="Stage" className="flex gap-1 overflow-x-auto p-0.5">{own.map((s, i) => { const on = s.id === stage?.id, past = stage?.kind === 'open' && s.kind === 'open' && i < at; return <button data-action="crm.deal-drawer.open-name" key={s.id} data-item={s.id} role="radio" aria-checked={on} disabled={!can} onClick={() => go(s.id)} className={cn('h-7.5 flex-1 rounded-md px-2.5 text-xs font-medium whitespace-nowrap', on ? s.kind === 'lost' ? 'bg-danger text-white dark:text-black' : 'bg-accent text-on-accent' : past ? 'bg-accent-soft text-accent-ink' : 'bg-sunken text-ink-2 hover:text-ink')}>{s.name}</button> })}</div>
      {stage?.kind === 'lost' && d.lost_reason && <p className="rounded-md bg-danger-soft px-3 py-2 text-sm">Lost: {d.lost_reason}</p>}
      <InlineFields resource="deals" row={d} fields={['name', 'value', 'currency', 'probability', 'expected_close', ['company_id', 'Company'], ['contact_id', 'Contact'], ['owner_id', 'Owner'], 'source', 'tags', 'notes']} /><RecordLookups resource="deals" row={d} />
      <Tabs data-action="crm.deal-drawer.tabs" value={tab} onChange={setTab} tabs={[{ value: 'activities', label: 'Activities' }, { value: 'emails', label: 'Emails' }, { value: 'everything', label: 'Everything' }, ...(fin.see ? [{ value: 'quotes', label: 'Quotes' }] : []), { value: 'thread', label: 'Discussion' }, { value: 'files', label: 'Files' }, { value: 'links', label: 'Connections' }, { value: 'history', label: 'History' }]}><div className="pt-4">
        <TabPanel value="everything"><Everything type="deal" id={d.id} start={{ deal_id: d.id, company_id: d.company_id, contact_id: d.contact_id, title: d.name, _labels: d._labels }} /></TabPanel>
        <TabPanel value="emails"><Emails about={{ deal_id: d.id }} /></TabPanel><TabPanel value="activities"><Activities filter={{ field: 'deal_id', op: 'eq', value: d.id }} defaults={{ deal_id: d.id, company_id: d.company_id, contact_id: d.contact_id }} /></TabPanel>
        {fin.see && <TabPanel value="quotes"><DocumentsPanel filter={{ field: 'deal_id', op: 'eq', value: d.id }} create={['quote']} defaults={{ deal_id: d.id, company_id: d.company_id, contact_id: d.contact_id, currency: d.currency, title: d.name, _labels: d._labels }} /></TabPanel>}
        <TabPanel value="thread"><UpdatesThread objectType="deal" objectId={d.id} /></TabPanel><TabPanel value="files"><FilesPanel type="deal" id={d.id} canWrite={can} /></TabPanel><TabPanel value="links"><Connections type="deal" id={d.id} /></TabPanel><TabPanel value="history"><EventFeed type="deal" id={d.id} /></TabPanel></div></Tabs></div>}</div>
    <Confirm data-action="crm.deal-drawer.delete-this-deal" open={ask} onOpenChange={setAsk} title="Delete this deal?" body="It moves to the trash and can be restored." action="Delete deal" loading={del.isPending} onConfirm={() => del.mutate(id, { onSuccess: () => { setAsk(false); onClose() } })} /></Drawer>
}
