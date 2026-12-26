'use client'
/** What came out of a question besides words: a page to look at before it is kept, something to allow, something done. */
import { useQueryClient } from '@tanstack/react-query'
import Link from 'next/link'
import { useMemo, useState } from 'react'
import { Check, LayoutDashboard, Maximize2, ChartNoAxesCombined, Undo2 } from 'lucide-react'
import { api } from '@/lib/api'
import { placed, type Card, type Turn } from '@/lib/assistant'
import { useAction, useMe } from '@/lib/data'
import { cn } from '@/lib/format'
import { WIDGETS, type Control, type DashFilters, type Widget } from '@/lib/widgets'
import { OneAsk } from '@/components/agents/requests'
import { OnDashboard } from '@/components/dashboards/data'
import { FilterBar } from '@/components/dashboards/filters'
import { Grid } from '@/components/dashboards/grid'
import { LiveWidget, Tile } from '@/components/dashboards/tile'
import { Button, Dialog } from '@/components/ui'

export function Cards({ t }: { t: Turn }) {
  if (!t.cards.length) return null
  return <div className="grid gap-2">{t.cards.map((c, i) => c.kind === 'request' ? (c.id ? <OneAsk key={i} id={c.id} /> : null) : c.kind === 'done' ? <p key={i} data-item="done" className="flex items-center gap-2 text-sm"><Check className="size-4 text-ok" />{c.name}: done</p> : <Preview key={i} t={t} c={c} i={i} />)}</div>
}
type Kept = { id: string; object_type: 'dashboard' | 'saved_report'; path: string; version: number | null; changed: boolean }
function Preview({ t, c, i }: { t: Turn; c: Card; i: number }) {
  const def = c.definition ?? {}, dash = c.kind === 'dashboard', qc = useQueryClient(), me = useMe().data, [full, setFull] = useState(false), [gone, setGone] = useState(false)
  const widgets = useMemo(() => (dash ? placed(def.widgets) : placed([{ type: def.type, settings: def.settings, title: c.name, x: 0, y: 0, w: 12, h: 6 }])).filter((w) => w.type in WIDGETS) as unknown as Widget[], [def, dash, c.name])
  const start = (dash ? def.start_with : def.filters) as DashFilters | undefined, [own, setOwn] = useState<DashFilters | null>(null), filters = own ?? start ?? {}, page = useMemo(() => ({ on: dash, controls: (def.filters as Control[] | undefined)?.length && dash ? (def.filters as Control[]) : [], cross: undefined }), [def, dash])
  const keep = useAction(() => api.post<Kept>(`/assistant/turns/${t.id}/cards/${i}/keep`), ['dashboards', 'saved_reports', 'widgets', 'history'], true), kept = keep.data, type = dash ? 'dashboard' : 'saved_report', path = kept?.path ?? (c.id ? (dash ? `/dashboards/${c.id}` : `/reports/saved/${c.id}`) : null)
  // Going back is a change like any other: the version before for a page that was there, the trash for one that wasn't.
  const undo = useAction(async () => { const id = kept?.id ?? c.id!; if (kept?.changed && kept.version && kept.version > 1) await api.post(`/history/${type}/${id}/${kept.version - 1}/restore`); else await api.del(`/r/${dash ? 'dashboards' : 'saved_reports'}/${id}`) }, ['dashboards', 'saved_reports', 'widgets', 'history'], true)
  const isKept = !!kept || !!c.kept, Sign = dash ? LayoutDashboard : ChartNoAxesCombined, most = 4, err = keep.error ?? undo.error
  return <section aria-label={`Preview of ${c.name}`} data-item="preview" data-value={isKept ? 'kept' : 'shown'} className="grid gap-2 rounded-md border border-line bg-surface p-3"><header className="flex items-start gap-2"><Sign className="mt-0.5 size-4 shrink-0 text-ink-3" /><div className="min-w-0 flex-1"><p className="truncate text-sm font-medium">{c.name}</p><p className="text-xs text-ink-2">{gone ? 'Undone' : isKept ? (c.changes ? `“${c.changes}” is changed for everyone who can open it.` : 'Kept. Only you see it until you share it.') : c.changes ? <strong data-item="changes" className="font-medium text-ink">Changes “{c.changes}”{c.changes !== c.name && ` and renames it to “${c.name}”`}, for everyone who can open it. Nothing is changed yet.</strong> : 'A preview with your figures. Nothing is kept yet.'}</p></div></header>
    <OnDashboard.Provider value={page}><div className="grid gap-2">{widgets.slice(0, most).map((w) => <div key={w.id} data-item={w.id} className="min-w-0"><p className="truncate text-xs text-ink-2">{w.title ?? WIDGETS[w.type].label}</p><div className={cn('min-w-0', w.type === 'number' ? 'h-16' : 'h-44')}><LiveWidget widget={w} filters={filters} /></div></div>)}{widgets.length > most && <p className="text-xs text-ink-3">And {widgets.length - most} more parts.</p>}</div>
      {full && <Dialog data-action="assistant.preview" open size="xl" onOpenChange={setFull} title={c.name} description={isKept ? undefined : 'A preview with your figures'}><div className="grid gap-3">{dash && page.controls.length > 0 && <FilterBar controls={page.controls} value={filters} onChange={setOwn} />}<Grid boxes={widgets.map(({ id, x, y, w, h }) => ({ id, x, y, w, h }))} editable={false} onLayout={() => {}} titleOf={(id) => widgets[Number(id)]?.title ?? ''}>{(id) => { const w = widgets.find((x) => x.id === id); return w && <div data-item={id} className="contents"><Tile widget={w} filters={filters} handle={null} editable={false} onEdit={() => {}} onCopy={() => {}} onDelete={() => {}} /></div> }}</Grid></div></Dialog>}</OnDashboard.Provider>
    {err && <p role="alert" className="text-sm text-danger">{err.message}</p>}
    <footer className="flex flex-wrap items-center gap-2">{!isKept && <Button data-action="assistant.keep" variant="primary" icon={Check} loading={keep.isPending} disabled={me?.role === 'guest'} onClick={() => keep.mutate(undefined, { onSuccess: () => void qc.invalidateQueries({ queryKey: ['assistant', 'chat'] }) })}>{c.id ? 'Make this change' : 'Keep it'}</Button>}{isKept && !gone && path && <Link data-action="assistant.open-kept" href={path} className="link text-sm">Open and edit</Link>}{kept && !gone && <Button data-action="assistant.undo" variant="ghost" icon={Undo2} loading={undo.isPending} onClick={() => undo.mutate(undefined, { onSuccess: () => setGone(true) })}>Undo</Button>}<Button data-action="assistant.look-closer" variant="ghost" icon={Maximize2} onClick={() => setFull(true)}>Full size</Button>{!isKept && <span className="text-xs text-ink-3">Or say what should be different.</span>}</footer>
  </section>
}
