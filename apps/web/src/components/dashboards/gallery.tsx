'use client'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { LayoutDashboard, Plus } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useDeferredValue, useMemo, useState } from 'react'
import { api, qs } from '@/lib/api'
import { useAction, useCan } from '@/lib/data'
import { WIDGETS, type Control, type DashFilters, type Widget, type WidgetType } from '@/lib/widgets'
import { useParam } from '@/components/business'
import { Icon } from '@/components/icon'
import { Button, Dialog, Empty, ErrorState, FormField, Input, PageFrame, SearchInput, Select, Skeleton } from '@/components/ui'
import { OnDashboard } from './data'
import { FilterBar } from './filters'
import { Grid } from './grid'
import { Tile } from './tile'

type Sketch = { type: WidgetType; title: string; x: number; y: number; w: number; h: number }
type Card = { key: string; name: string; about: string; area: string[]; for: string[]; icon: string; widgets: Sketch[]; left_out: number }
const CRUMBS = [{ label: 'Dashboards', href: '/dashboards' }]

/** What a tile looks like from far away. Only a drawing: the real figures are one click further. */
function Mark({ t, i }: { t: WidgetType; i: number }) {
  const bars = [0.5, 0.8, 0.35, 0.95, 0.6, 0.75], c = 'fill-ink-3', at = (k: number) => bars[(k + i) % 6]!
  if (['number', 'progress', 'countdown', 'gauge'].includes(t)) return <><rect x="6" y="6" width="34" height="9" rx="2" className="fill-ink-2" /><rect x="6" y="20" width="52" height="4" rx="2" className={c} opacity=".5" /></>
  if (['bar', 'stacked_bar', 'report', 'combo', 'waterfall', 'multiples'].includes(t)) return <>{bars.map((_, k) => <rect key={k} x={8 + k * 15} y={56 - at(k) * 46} width="9" height={at(k) * 46} rx="1.5" className={c} />)}</>
  if (['hbar', 'funnel', 'bullet', 'workload', 'gantt'].includes(t)) return <>{[0, 1, 2, 3].map((k) => <rect key={k} x="8" y={8 + k * 13} width={(t === 'funnel' ? 1 - k * 0.22 : at(k)) * 82} height="7" rx="1.5" className={c} />)}</>
  if (['line', 'area'].includes(t)) return <path d={`M6 ${50 - at(0) * 30}L28 ${50 - at(1) * 30}L50 ${50 - at(2) * 30}L72 ${50 - at(3) * 30}L94 ${50 - at(4) * 30}`} className="fill-none stroke-ink-3" strokeWidth="2.5" />
  if (['pie', 'donut', 'radar'].includes(t)) return <><circle cx="50" cy="32" r="18" className="fill-none stroke-line-strong" strokeWidth="9" /><circle cx="50" cy="32" r="18" className="fill-none stroke-ink-3" strokeWidth="9" strokeDasharray="50 113" /></>
  if (['heatmap', 'calendar_heat', 'treemap', 'pivot', 'calendar'].includes(t)) return <>{Array.from({ length: 24 }, (_, k) => <rect key={k} x={8 + (k % 6) * 14.5} y={7 + Math.floor(k / 6) * 13} width="12" height="10" rx="1.5" className={c} opacity={0.2 + at(k * 5) * 0.8} />)}</>
  if (t === 'battery') return <><rect x="6" y="9" width="50" height="10" rx="2" className="fill-ink-2" /><rect x="58" y="9" width="24" height="10" rx="2" className={c} /><rect x="84" y="9" width="10" height="10" rx="2" className="fill-line-strong" /></>
  return <>{[0, 1, 2, 3].map((k) => <rect key={k} x="8" y={9 + k * 13} width={k === 0 ? 84 : 84 - at(k) * 24} height="4" rx="2" className={c} opacity={k === 0 ? 1 : 0.5} />)}</>
}
function Drawing({ widgets }: { widgets: Sketch[] }) { const rows = 11; return <svg viewBox={`0 0 1200 ${rows * 62}`} aria-hidden className="block w-full rounded-md bg-sunken p-1.5">{widgets.filter((w) => w.y < rows).map((w, i) => w.type === 'text' ? <rect key={i} x={w.x * 100 + 10} y={w.y * 62 + 24} width="180" height="16" rx="4" className="fill-ink-2" /> : <g key={i}><rect x={w.x * 100 + 6} y={w.y * 62 + 6} width={w.w * 100 - 12} height={w.h * 62 - 12} rx="10" className="fill-surface stroke-line" strokeWidth="2" /><svg x={w.x * 100 + 6} y={w.y * 62 + 6} width={w.w * 100 - 12} height={w.h * 62 - 12} viewBox="0 0 100 64" preserveAspectRatio="xMinYMid meet"><Mark t={w.type} i={i} /></svg></g>)}</svg> }

function Create({ template, name, onClose }: { template?: string; name: string; onClose: () => void }) {
  const router = useRouter(), [n, setN] = useState(template ? name : ''), [who, setWho] = useState('private')
  const go = useAction(() => api.post<{ id: string }>('/dashboards/build', { ...(template ? { template } : { widgets: [] }), name: n.trim() || name, visibility: who === 'private' ? 'private' : 'main', everyone: who === 'edit' ? 'edit' : 'view' }), ['dashboards'], true), save = () => go.mutate(undefined, { onSuccess: (d) => router.push(`/dashboards/${d.id}`) })
  return <Dialog data-action="dashboards.list.dashboard.new-dashboard" open onOpenChange={onClose} title={template ? 'Use this dashboard' : 'New dashboard'} size="sm" footer={<><Button data-action="dashboards.list.cancel" onClick={onClose}>Cancel</Button><Button data-action="dashboards.list.create-dashboard" variant="primary" loading={go.isPending} onClick={save}>Create dashboard</Button></>}><form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); save() }}><FormField label="Name" error={go.error?.message}>{(p) => <Input data-action="dashboards.list.name" {...p} autoFocus value={n} placeholder={name} onChange={(e) => setN(e.target.value)} />}</FormField><FormField label="Who can open it" hint="You can name people and teams later.">{(p) => <Select data-action="dashboards.list.who-can-see-it" {...p} value={who} onChange={(v) => v && setWho(v)} options={[{ value: 'private', label: 'Only me' }, { value: 'view', label: 'Everyone can look' }, { value: 'edit', label: 'Everyone can change it' }]} />}</FormField></form></Dialog>
}
export function Gallery() {
  const [text, setText] = useState(''), q = useDeferredValue(text), [area, setArea] = useParam('area'), [who, setWho] = useParam('for'), [blank, setBlank] = useState(false), can = useCan()('work', true)
  const g = useQuery({ queryKey: ['dashboards', 'gallery', q, area, who], placeholderData: keepPreviousData, queryFn: () => api.get<{ dashboards: Card[]; areas: string[]; personas: string[] }>(`/dashboards/gallery${qs({ q, area, persona: who })}`) }), d = g.data
  return <PageFrame title="Ready-made dashboards" icon={LayoutDashboard} crumbs={CRUMBS} actions={can && <Button data-action="dashboards.gallery.start-empty" icon={Plus} onClick={() => setBlank(true)}>Start empty</Button>} toolbar={<><SearchInput data-action="dashboards.gallery.search" value={text} onChange={setText} placeholder="Find a dashboard" className="w-56" /><Select data-action="dashboards.gallery.persona" aria-label="For whom" className="h-8 w-44" clearable placeholder="For everyone" value={who || null} options={(d?.personas ?? []).map((p) => ({ value: p, label: p }))} onChange={setWho} /><div role="group" aria-label="Area" className="flex gap-1 overflow-x-auto">{['', ...(d?.areas ?? [])].map((a) => <button key={a} data-action="dashboards.gallery.area" data-item={a || 'all'} aria-pressed={area === a} onClick={() => setArea(a)} className="h-7.5 shrink-0 rounded-full px-3 text-sm text-ink-2 hover:bg-hover aria-pressed:bg-accent-soft aria-pressed:font-medium aria-pressed:text-accent-ink">{a || 'All'}</button>)}</div></>}>
    {g.error ? <ErrorState error={g.error} retry={() => g.refetch()} /> : !d ? <div className="grid gap-4 @min-[34rem]/pane:grid-cols-2 @min-[58rem]/pane:grid-cols-3">{Array.from({ length: 6 }, (_, i) => <Skeleton key={i} className="h-64" />)}</div> : !d.dashboards.length ? <Empty title="No dashboard matches that" body="Try fewer words, or start with an empty one." /> : <ul className="grid gap-4 @min-[34rem]/pane:grid-cols-2 @min-[58rem]/pane:grid-cols-3">{d.dashboards.map((c) => <li key={c.key} data-item={c.key}><Link data-action="dashboards.list.open-name" data-item={c.key} href={`/dashboards/gallery/${c.key}`} className="card flex h-full flex-col p-3 transition-colors hover:border-ink-3"><Drawing widgets={c.widgets} /><span className="mt-3 flex items-center gap-2 font-medium"><Icon name={c.icon} className="size-4 text-ink-3" />{c.name}</span><span className="mt-0.5 flex-1 text-sm text-ink-2">{c.about}</span><span className="mt-2 text-xs text-ink-3">{c.for.join(', ')}. {c.widgets.length} widgets{c.left_out > 0 && `, ${c.left_out} left out that you have no access to`}</span></Link></li>)}</ul>}
    {blank && <Create name="New dashboard" onClose={() => setBlank(false)} />}</PageFrame>
}
type Definition = { name: string; description?: string; filters: Control[]; start_with?: DashFilters; widgets: Omit<Widget, 'id'>[] }
export function GalleryPreview({ id }: { id: string }) {
  const g = useQuery({ queryKey: ['dashboards', 'gallery', 'one', id], queryFn: () => api.get<Definition>(`/dashboards/gallery/${encodeURIComponent(id)}`) }), d = g.data, [own, setOwn] = useState<DashFilters | null>(null), [use, setUse] = useState(false), can = useCan()('work', true), widgets = useMemo(() => (d?.widgets ?? []).map((w, i) => ({ ...w, id: String(i) }) as Widget), [d]), filters = own ?? d?.start_with ?? {}
  const page = useMemo(() => ({ on: true, controls: d?.filters ?? [], cross: undefined }), [d]); if (g.error) return <PageFrame title="Not found" crumbs={CRUMBS}><ErrorState error={g.error} retry={() => g.refetch()} /></PageFrame>
  return <OnDashboard.Provider value={page}><div data-scroll className="h-full overflow-auto"><PageFrame title={d?.name ?? 'Dashboard'} crumbs={[...CRUMBS, { label: 'Ready-made', href: '/dashboards/gallery' }]} actions={can && d && <Button data-action="dashboards.gallery.use" variant="primary" onClick={() => setUse(true)}>Use this dashboard</Button>} toolbar={d && <FilterBar controls={d.filters} value={filters} onChange={setOwn} end={<span className="text-sm text-ink-2">A preview with your own data</span>} />}>{d?.description && <p className="mb-4 text-sm text-ink-2">{d.description}</p>}{!d ? <Skeleton className="h-96" /> : <Grid boxes={widgets.map(({ id, x, y, w, h }) => ({ id, x, y, w, h }))} editable={false} onLayout={() => {}} titleOf={(i) => widgets[Number(i)]?.title ?? ''}>{(i) => { const w = widgets[Number(i)]; return w && WIDGETS[w.type] && <div data-item={i} className="contents"><Tile widget={w} filters={filters} handle={null} editable={false} onEdit={() => {}} onCopy={() => {}} onDelete={() => {}} /></div> }}</Grid>}</PageFrame></div>{use && d && <Create template={id} name={d.name} onClose={() => setUse(false)} />}</OnDashboard.Provider>
}
