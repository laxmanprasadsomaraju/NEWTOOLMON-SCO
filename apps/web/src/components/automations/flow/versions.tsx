'use client'
import { useQuery } from '@tanstack/react-query'
import { RotateCcw } from 'lucide-react'
import { useState } from 'react'
import { api } from '@/lib/api'
import { useAction, useMembers } from '@/lib/data'
import type { BoardDef } from '@/lib/fields'
import { cn, date } from '@/lib/format'
import { useRows } from '@/lib/rows'
import { all, type Flow, type FlowCatalog, type Workflow } from '@/lib/workflow'
import { Button, Dialog, ErrorState, Skeleton } from '@/components/ui'
import { Canvas } from './canvas'
type Version = { version: number; note: string | null; published_at: string; published_by_name: string | null; open_runs: number }
const differ = (a: Flow, b: Flow) => { const m = (f: Flow) => new Map(all(f.flow).map((s) => [s.id, JSON.stringify({ ...s, branches: s.branches?.map((x) => ({ ...x, steps: 0 })), else: 0, steps: 0, timeout: 0, approved: 0, declined: 0 })])); const x = m(a), y = m(b); return { added: [...y.keys()].filter((k) => !x.has(k)).length, removed: [...x.keys()].filter((k) => !y.has(k)).length, changed: [...y].filter(([k, v]) => x.has(k) && x.get(k) !== v).length } }
export function Versions({ w, flow, catalog, def, onClose, onRestored }: { w: Workflow; flow: Flow; catalog: FlowCatalog; def?: BoardDef; onClose: () => void; onRestored: (w: Workflow) => void }) {
  const list = useRows<Version>(['automations', 'versions', w.id], `/automations/${w.id}/versions`), [at, setAt] = useState(w.version), one = useQuery({ queryKey: ['automations', 'version', w.id, at], queryFn: () => api.get<{ definition: Flow }>(`/automations/${w.id}/versions/${at}`), staleTime: Infinity }), names = new Map((useMembers().data ?? []).map((m) => [m.user_id, m.name])), back = useAction(() => api.post<Workflow>(`/automations/${w.id}/versions/${at}/restore`), ['automations'])
  const d = one.data && differ(flow, one.data.definition), same = d && !d.added && !d.removed && !d.changed
  return <Dialog data-action="flow.versions.versions" open onOpenChange={onClose} title="Versions" size="xl" footer={<><span className="mr-auto self-center text-sm text-ink-2">{d && (same ? 'The same steps as in the editor.' : `Compared with the editor: ${d.added} more, ${d.removed} fewer, ${d.changed} different.`)}</span><Button data-action="flow.versions.close" onClick={onClose}>Close</Button><Button data-action="flow.versions.bring-back-as-a-draft" variant="primary" icon={RotateCcw} loading={back.isPending} disabled={!one.data} onClick={() => back.mutate(undefined, { onSuccess: onRestored })}>Bring back as a draft</Button></>}>
    <div className="grid gap-4 md:grid-cols-[16rem_minmax(0,1fr)]">{list.error ? <ErrorState error={list.error} /> : !list.data ? <Skeleton className="h-40" /> : <ul className="grid content-start gap-1">{list.data.map((v) => <li key={v.version} data-item={v.version}><button data-action="flow.versions.version-published-someone-who-left-open" aria-pressed={v.version === at} onClick={() => setAt(v.version)} className={cn('w-full rounded-md px-3 py-2 text-left hover:bg-hover', v.version === at && 'bg-active')}><span className="block text-sm font-medium">Version {v.version}{v.version === w.version && ' (published)'}</span><span className="block text-xs text-ink-2">{date(v.published_at, 'd MMM yyyy, HH:mm')}, {v.published_by_name ?? 'someone who left'}</span>{v.note && <span className="block text-sm text-ink-2">{v.note}</span>}{v.open_runs > 0 && <span className="text-xs text-ink-3">{v.open_runs} open runs</span>}</button></li>)}</ul>}
      <div className="max-h-[60vh] overflow-auto rounded-xl bg-sunken/40 py-3">{one.data ? <Canvas flow={one.data.definition} catalog={catalog} def={def} people={(id) => names.get(id)} problems={[]} pick={null} onPick={() => {}} /> : <Skeleton className="mx-auto h-60 w-72" />}</div></div></Dialog>
}
