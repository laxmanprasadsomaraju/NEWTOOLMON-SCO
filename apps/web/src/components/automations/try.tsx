'use client'
import { useQuery } from '@tanstack/react-query'
import { Check, X } from 'lucide-react'
import { useState } from 'react'
import { api, type Page } from '@/lib/api'
import type { Automation, Catalog, StepResult } from '@/lib/automation'
import { useAction } from '@/lib/data'
import { human } from '@/lib/format'
import { RefPicker } from '@/components/records'
import { Button, Dialog, FormField, Select, Textarea } from '@/components/ui'
export function Steps({ steps, catalog }: { steps: StepResult[]; catalog?: Catalog }) { return <ol className="grid gap-1.5">{steps.map((s, i) => { const bad = !!s.error || s.status === 'failed'; return <li key={i} className="flex items-start gap-2 text-sm">{bad ? <X className="mt-0.5 size-4 shrink-0 text-danger" /> : <Check className="mt-0.5 size-4 shrink-0 text-ok" />}<span><span className="font-medium">{catalog?.actions.find((a) => a.type === s.type)?.label ?? human(s.type)}</span>{(s.summary ?? s.detail) && <span className="text-ink-2">: {s.summary ?? s.detail}</span>}{s.error && <span className="block text-danger">{s.error}</span>}</span></li> })}</ol> }
/** Shows what an automation would do to something real. The engine performs it and rolls it back, so nothing changes. */
export function TryDialog({ auto, catalog, onClose }: { auto: Automation; catalog?: Catalog; onClose: () => void }) {
  const [item, setItem] = useState<string | null>(null), [q, setQ] = useState(''), [record, setRecord] = useState<string | null>(null), [body, setBody] = useState('{\n  "title": "Example"\n}'), [bad, setBad] = useState(''), t = auto.trigger, hook = t.type === 'webhook_received', res = t.resource as string | undefined
  const items = useQuery({ queryKey: ['board', auto.board_id, 'try', q], enabled: !!auto.board_id && !hook, queryFn: () => api.post<Page>(`/boards/${auto.board_id}/items/query`, { q: q || undefined, limit: 30, include_subitems: true }) })
  const go = useAction((b: object) => api.post<{ matched: boolean; actions: StepResult[] }>(`/automations/${auto.id}/test`, b), [], true)
  const run = () => { let payload; if (hook) try { payload = JSON.parse(body); setBad('') } catch { setBad('This is not valid JSON'); return } go.mutate({ item_id: item ?? undefined, record_id: record ?? undefined, payload }) }
  return <Dialog data-action="automations.try.try" open onOpenChange={onClose} title={`Try “${auto.name}”`} description="See what would happen. Nothing is changed, sent or posted." footer={<><Button data-action="automations.try.close" onClick={onClose}>Close</Button><Button data-action="automations.try.try-it" variant="primary" loading={go.isPending} disabled={!hook && ((!!auto.board_id && t.type !== 'every' && !item) || (!!res && !record))} onClick={run}>Try it</Button></>}><div className="grid gap-4">
    {hook ? <FormField label="Data the other system sends" error={bad}>{(p) => <Textarea data-action="automations.try.data-the-other-system-sends" {...p} rows={6} className="font-mono text-xs" value={body} onChange={(e) => setBody(e.target.value)} />}</FormField> : res ? <FormField label="Record">{(p) => <RefPicker data-action="automations.try.record" {...p} resource={res} value={record} onChange={setRecord} />}</FormField> : auto.board_id ? <FormField label="Item">{(p) => <Select data-action="automations.try.item" {...p} clearable={t.type === 'every'} value={item} onChange={setItem} onSearch={setQ} placeholder={t.type === 'every' ? 'None' : 'Choose an item'} options={(items.data?.data ?? []).map((i) => ({ value: i.id, label: i.name, hint: i.key }))} />}</FormField> : <p className="text-sm text-ink-2">This one runs on a schedule and needs nothing to act on.</p>}
    {go.error && <p role="alert" className="text-sm text-danger">{go.error.message}</p>}{go.data && <div role="status" className="grid gap-2 border-t border-line pt-3">{!go.data.matched && <p className="text-sm font-medium">The conditions don&apos;t match this, so it would not run. If they did:</p>}{go.data.actions.length ? <Steps steps={go.data.actions} catalog={catalog} /> : <p className="text-sm text-ink-2">No steps ran.</p>}</div>}</div></Dialog>
}
