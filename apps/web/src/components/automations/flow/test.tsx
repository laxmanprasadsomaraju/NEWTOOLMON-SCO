'use client'
import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api, type Page } from '@/lib/api'
import { useAction } from '@/lib/data'
import { all, recordOf, unmetText, type Flow, type FlowCatalog, type RunStep, type Workflow } from '@/lib/workflow'
import { RefPicker } from '@/components/records'
import { Button, Dialog, FormField, Select, Textarea } from '@/components/ui'
import { Timeline } from './timeline'
type Result = { matched: boolean; why: Parameters<typeof unmetText>[0][]; status: string; error: string | null; steps: RunStep[]; definition: Flow }
/** Goes through the draft with something real. The engine rolls all of it back. */
export function TestDialog({ w, flow, catalog, onClose }: { w: Workflow; flow: Flow; catalog: FlowCatalog; onClose: () => void }) {
  const [item, setItem] = useState<string | null>(null), [q, setQ] = useState(''), [record, setRecord] = useState<string | null>(null), [body, setBody] = useState('{\n  "title": "Example"\n}'), [bad, setBad] = useState(''), [assume, setAssume] = useState<Record<string, string>>({}), res = recordOf(flow), hook = flow.triggers.some((t) => t.type === 'webhook_received')
  const items = useQuery({ queryKey: ['board', w.board_id, 'try', q], enabled: !!w.board_id, queryFn: () => api.post<Page>(`/boards/${w.board_id}/items/query`, { q: q || undefined, limit: 30, include_subitems: true }) })
  const go = useAction(() => { let payload; if (hook) try { payload = JSON.parse(body); setBad('') } catch { setBad('This is not valid JSON'); return Promise.reject(new Error('Correct the data first')) } return api.post<Result>(`/automations/${w.id}/test`, { item_id: item ?? undefined, record_id: record ?? undefined, payload, assume }) }, [], true)
  const forks = all(flow.flow).filter((s) => s.type === 'approval' || (s.type === 'wait' && s.timeout_amount)), r = go.data
  return <Dialog open onOpenChange={onClose} title="Test this workflow" size="lg" description="See the way it takes. Nothing is changed, sent or posted, and waits are skipped." footer={<><Button onClick={onClose}>Close</Button><Button variant="primary" loading={go.isPending} disabled={!!res && !record} onClick={() => go.mutate(undefined)}>Test</Button></>}><div className="grid gap-4">
    {res && <FormField label="Record">{(p) => <RefPicker {...p} resource={res} value={record} onChange={setRecord} />}</FormField>}{w.board_id && !res && <FormField label="Item">{(p) => <Select {...p} clearable value={item} onChange={setItem} onSearch={setQ} placeholder="Choose an item" options={(items.data?.data ?? []).map((i) => ({ value: i.id, label: i.name, hint: i.key }))} />}</FormField>}{hook && <FormField label="Data the other system sends" error={bad}>{(p) => <Textarea {...p} rows={5} className="font-mono text-xs" value={body} onChange={(e) => setBody(e.target.value)} />}</FormField>}
    {forks.length > 0 && <div className="grid gap-3 sm:grid-cols-2">{forks.map((s) => <FormField key={s.id} data-item={s.id} label={s.type === 'approval' ? `Answer to “${s.title || 'the question'}”` : 'If it waits here'}>{(p) => <Select {...p} value={assume[s.id] ?? (s.type === 'approval' ? 'approved' : 'happened')} options={s.type === 'approval' ? [{ value: 'approved', label: 'Approved' }, { value: 'declined', label: 'Declined' }] : [{ value: 'happened', label: 'It happens' }, { value: 'timeout', label: 'Time runs out' }]} onChange={(v) => setAssume({ ...assume, [s.id]: v! })} />}</FormField>)}</div>}
    {go.error && <p role="alert" className="text-sm text-danger">{go.error.message}</p>}{r && <div role="status" className="grid gap-3 border-t border-line pt-3">{!r.matched && <p className="text-sm"><span className="font-medium">It would not start:</span> {r.why.map(unmetText).join('; ') || 'the conditions don’t match'}. If it did:</p>}<Timeline steps={r.steps} flow={r.definition} catalog={catalog} />{r.status === 'ok' && <p className="text-sm text-ok">It gets to the end.</p>}</div>}</div></Dialog>
}
