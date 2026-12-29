'use client'
import { Handshake, Plus, Settings2 } from 'lucide-react'
import { useMemo, useState } from 'react'
import type { Filter } from '@/lib/api'
import { useCan, useList, useMembers } from '@/lib/data'
import { Avatar, Button, Empty, ErrorState, PageFrame, SearchInput, Select, Skeleton, Tabs } from '@/components/ui'
import { RecordDialog, RecordTable } from '@/components/records'
import { useBase, useParam } from '@/components/business'
import { CloseDealDialog, type Closing } from './close-deal'
import { DealBoard } from './deal-board'
import { DealDrawer } from './deal-drawer'
import { DealForecast } from './forecast'
import { PipelineEditor } from './pipeline-editor'
import { usePipelines } from './use-pipeline'
import { useScoreColumn } from './scores'

const FIELDS = ['name', 'company_id', 'contact_id', 'value', 'currency', 'expected_close', 'probability', 'owner_id', 'source', 'tags', 'notes']
export function OwnerFilter({ value, onChange, label = 'Any owner' }: { value: string; onChange: (v: string | null) => void; label?: string }) { const members = useMembers(); return <Select data-action="crm.deals-page.value" aria-label={label} className="h-7.5 w-40" placeholder={label} clearable value={value || null} onChange={onChange} options={(members.data ?? []).filter((m) => m.active || m.user_id === value).map((m) => ({ value: m.user_id, label: m.name, icon: <Avatar name={m.name} src={m.avatar_url} color={m.color} size={18} /> }))} /> }
export function DealsPage() {
  const score = useScoreColumn('deals')
  const [view, setView] = useParam('view', 'board'); const [open, setOpen] = useParam('deal'); const [picked, setPicked] = useParam('pipeline'); const [owner, setOwner] = useParam('owner'); const [q, setQ] = useState(''); const [adding, setAdding] = useState<string | true | null>(null); const [editor, setEditor] = useState(false); const [closing, setClosing] = useState<Closing | null>(null)
  const can = useCan()('crm', true); const base = useBase(); const p = usePipelines(); const pid = p.pipelines.find((x) => x.id === picked)?.id ?? p.pipelines.find((x) => x.is_default)?.id ?? p.pipelines[0]?.id
  const stages = useMemo(() => p.stages.filter((s) => s.pipeline_id === pid), [p.stages, pid]); const and: Filter[] = [{ field: 'pipeline_id', op: 'eq', value: pid }]; if (owner) and.push({ field: 'owner_id', op: 'eq', value: owner }); const filter = { and }
  const list = useList('deals', { filter, limit: 1000, sort: 'position,-created_at' }, !!pid && view !== 'list'); const all = list.data?.data
  const deals = useMemo(() => { const t = q.trim().toLowerCase(); return (all ?? []).filter((d) => !t || `${d.name} ${d._labels?.company_id ?? ''} ${d._labels?.contact_id ?? ''}`.toLowerCase().includes(t)) }, [all, q])
  const pad = 'px-4 pb-8 sm:px-6'
  const body = p.error ? <ErrorState error={p.error} retry={p.refetch} /> : !p.loading && !pid ? <Empty icon={Handshake} title="Set up your pipeline" body="Stages are the steps a deal goes through from first contact to signature." action={can && <Button data-action="crm.deals-page.create-pipeline" variant="primary" onClick={() => setEditor(true)}>Create pipeline</Button>} />
    : view === 'list' && pid ? <div className={pad}><RecordTable resource="deals" filter={filter} columns={['name', ...score, { key: 'company_id', label: 'Company' }, { key: 'stage_id', label: 'Stage' }, 'value', { key: 'probability', label: 'Likely, %' }, 'expected_close', { key: 'owner_id', label: 'Owner' }, 'source']} onOpen={(r) => setOpen(r.id)} canCreate={false} empty={{ title: 'No deals here yet', body: 'Add one with New deal.' }} /></div>
    : list.error ? <ErrorState error={list.error} retry={() => list.refetch()} /> : p.loading || !all ? <div className="flex gap-2.5 overflow-hidden px-4 sm:px-6">{[1, 2, 3, 4, 5].map((i) => <Skeleton key={i} className="h-96 w-[278px] shrink-0" />)}</div>
    : <div className="flex h-full flex-col">{(list.data?.total ?? 0) > 1000 && <p role="status" className="px-6 pb-2 text-sm text-warn">Showing 1,000 of {list.data!.total} deals. Filter by owner to see the rest.</p>}{view === 'forecast' ? <div className={pad}><DealForecast deals={deals} stages={stages} onOpen={setOpen} /></div> : <div className="min-h-0 flex-1"><DealBoard deals={deals} stages={stages} canWrite={can} onOpen={setOpen} onAdd={setAdding} onClose={setClosing} /></div>}</div>
  return <PageFrame title="Deals" icon={Handshake} flush actions={<>{can && <Button data-action="crm.deals-page.edit-stages" icon={Settings2} onClick={() => setEditor(true)}>Edit stages</Button>}{can && pid && <Button data-action="crm.deals-page.new-deal" variant="primary" icon={Plus} onClick={() => setAdding(true)}>New deal</Button>}</>} toolbar={<><Tabs data-action="crm.deals-page.tabs" className="mr-2" value={view} onChange={setView} tabs={[{ value: 'board', label: 'Board' }, { value: 'list', label: 'List' }, { value: 'forecast', label: 'Forecast' }]} />{p.pipelines.length > 1 && <Select data-action="crm.deals-page.pipeline" aria-label="Pipeline" className="h-7.5 w-40" value={pid} onChange={setPicked} options={p.pipelines.map((x) => ({ value: x.id, label: x.name }))} />}<OwnerFilter value={owner} onChange={setOwner} />{view !== 'list' && <SearchInput data-action="crm.deals-page.filter-deals" value={q} onChange={setQ} placeholder="Filter deals" className="w-44" />}</>}>
    {body}<DealDrawer id={open} onClose={() => setOpen(null)} onCloseDeal={setClosing} /><CloseDealDialog closing={closing} onDone={() => setClosing(null)} /><PipelineEditor open={editor} onOpenChange={setEditor} pipeline={pid} onPick={setPicked} />
    <RecordDialog resource="deals" open={!!adding} onOpenChange={() => setAdding(null)} fields={FIELDS} defaults={{ pipeline_id: pid, stage_id: typeof adding === 'string' ? adding : stages.find((s) => s.kind === 'open')?.id, currency: base, owner_id: owner || undefined }} onSaved={(r) => setOpen(r.id)} /></PageFrame>
}
