'use client'
import { Copy, Expand, Lock, MoreHorizontal, Pencil, Plus, Printer, RefreshCw, Save, Share2, Shrink, Trash2, Users } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { api, type Page, type Row } from '@/lib/api'
import { useAction, useCan, useList, useMe, useRemove, useRow, useSave } from '@/lib/data'
import { cn } from '@/lib/format'
import { changed, findSpace, type Box } from '@/lib/grid'
import { WIDGETS, type DashFilters, type Widget } from '@/lib/widgets'
import { FavouriteButton } from '@/components/favourite'
import { RecordDialog } from '@/components/records'
import { ShareDialog } from '@/components/share-dialog'
import { Button, Confirm, Empty, ErrorState, IconButton, Menu, PageFrame, Skeleton } from '@/components/ui'
import { WidgetDialog } from './config'
import type { Draft } from './data'
import { FilterBar } from './filters'
import { Grid } from './grid'
import { Tile } from './tile'

export function DashboardPage({ id }: { id: string }) {
  const dash = useRow('dashboards', id), params = { filter: { field: 'dashboard_id', op: 'eq' as const, value: id }, limit: 200 }, list = useList<Widget>('widgets', params), qc = useQueryClient(), router = useRouter(), me = useMe().data, can = useCan()('work', true)
  const saved = (dash.data?.settings ?? {}) as { filters?: DashFilters }, [own, setOwn] = useState<DashFilters | null>(null), filters = own ?? saved.filters ?? {}, [edit, setEdit] = useState<Widget | 'new' | null>(null), [gone, setGone] = useState<Widget | null>(null), [rename, setRename] = useState(false), [share, setShare] = useState(false), [drop, setDrop] = useState(false), [full, setFull] = useState(false), root = useRef<HTMLDivElement>(null)
  const saveDash = useSave('dashboards'), saveW = useSave('widgets'), delW = useRemove('widgets'), delD = useRemove('dashboards'), key = ['widgets', 'list', params]
  const layout = useAction((b: Box[]) => api.post('/r/widgets/bulk', { update: b.map(({ id, x, y, w, h }) => ({ id, x, y, w, h })) }), ['widgets'])
  const copy = useAction(async () => { const d = await api.post<Row>('/r/dashboards', { name: `${dash.data!.name} copy`, description: dash.data!.description ?? undefined, visibility: dash.data!.visibility, settings: dash.data!.settings }); const w = list.data?.data ?? []; if (w.length) await api.post('/r/widgets/bulk', { create: w.map((x) => ({ dashboard_id: d.id, type: x.type, title: x.title, settings: x.settings, x: x.x, y: x.y, w: x.w, h: x.h })) }); return d }, ['dashboards'])
  useEffect(() => { const f = () => setFull(document.fullscreenElement === root.current); document.addEventListener('fullscreenchange', f); return () => document.removeEventListener('fullscreenchange', f) }, [])
  if (dash.error || list.error) return <ErrorState error={dash.error ?? list.error} retry={() => { void dash.refetch(); void list.refetch() }} />
  if (!dash.data || !list.data) return <div className="grid gap-3 p-6 md:grid-cols-4">{Array.from({ length: 6 }, (_, i) => <Skeleton key={i} className={cn('h-40', i > 3 && 'h-72 md:col-span-2')} />)}</div>
  const d = dash.data, widgets = list.data.data, boxes: Box[] = widgets.map(({ id, x, y, w, h }) => ({ id, x, y, w, h })), dirty = JSON.stringify(filters) !== JSON.stringify(saved.filters ?? {})
  const onLayout = (next: Box[]) => { const diff = changed(boxes, next); if (!diff.length) return; qc.setQueryData<Page<Widget>>(key, (o) => o && { ...o, data: o.data.map((w) => ({ ...w, ...next.find((b) => b.id === w.id) })) }); layout.mutate(diff, { onError: () => void list.refetch() }) }
  const put = (x: Draft) => { const def = WIDGETS[x.type]; if (edit && edit !== 'new') saveW.mutate({ id: edit.id, type: x.type, title: x.title, settings: x.settings }, { onSuccess: () => setEdit(null) }); else saveW.mutate({ dashboard_id: id, type: x.type, title: x.title, settings: x.settings, ...findSpace(boxes, def.w, def.h), w: def.w, h: def.h }, { onSuccess: () => setEdit(null) }) }
  const refresh = () => void qc.invalidateQueries({ predicate: (q) => q.queryKey.includes('widget') })
  return <div ref={root} data-scroll className="print-root h-full overflow-auto bg-bg"><PageFrame title={d.name} actions={<div className="no-print flex items-center gap-1.5"><FavouriteButton type="dashboard" id={id} label={d.name} url={`/dashboards/${id}`} /><IconButton label="Refresh figures" icon={RefreshCw} onClick={refresh} /><IconButton label={full ? 'Leave full screen' : 'Full screen'} icon={full ? Shrink : Expand} onClick={() => void (full ? document.exitFullscreen() : root.current?.requestFullscreen())} />{can && <Button icon={Share2} onClick={() => setShare(true)}>Share</Button>}
    <Menu align="end" trigger={<Button variant="ghost" size="icon" aria-label="Dashboard options" icon={MoreHorizontal} />} items={[can && { label: 'Rename', icon: Pencil, onSelect: () => setRename(true) }, can && d.created_by === me?.user.id && { label: d.visibility === 'private' ? 'Share with the organisation' : 'Make private', icon: d.visibility === 'private' ? Users : Lock, onSelect: () => saveDash.mutate({ id, visibility: d.visibility === 'private' ? 'main' : 'private' }) }, { label: 'Print or save as PDF', icon: Printer, onSelect: () => setTimeout(() => print(), 50) }, can && { label: 'Duplicate', icon: Copy, onSelect: () => copy.mutate(undefined, { onSuccess: (r) => router.push(`/dashboards/${r.id}`) }) }, can && { label: 'Delete dashboard', icon: Trash2, danger: true, onSelect: () => setDrop(true) }]} />{can && <Button variant="primary" icon={Plus} onClick={() => setEdit('new')}>Add widget</Button>}</div>}
    toolbar={<FilterBar value={filters} onChange={setOwn} end={can && dirty && <Button variant="ghost" icon={Save} loading={saveDash.isPending} onClick={() => saveDash.mutate({ id, settings: { ...saved, filters } }, { onSuccess: () => setOwn(null) })}>Save as default</Button>} />}>
    {d.description && <p className="mb-4 max-w-2xl text-sm text-ink-2">{d.description}</p>}{!widgets.length ? <Empty title="Nothing here yet" body="Add figures, charts, lists, a timeline or notes. They all follow the filters above." action={can && <Button variant="primary" icon={Plus} onClick={() => setEdit('new')}>Add widget</Button>} /> : <Grid boxes={boxes} editable={can} onLayout={onLayout} titleOf={(x) => { const w = widgets.find((y) => y.id === x); return w?.title || WIDGETS[w?.type ?? 'text']?.label || 'Widget' }}>{(x, handle) => { const w = widgets.find((y) => y.id === x); return w && <Tile widget={w} filters={filters} handle={handle} editable={can} onEdit={() => setEdit(w)} onCopy={() => saveW.mutate({ dashboard_id: id, type: w.type, title: w.title, settings: w.settings, ...findSpace(boxes, w.w, w.h), w: w.w, h: w.h })} onDelete={() => setGone(w)} /> }}</Grid>}</PageFrame>
    <WidgetDialog key={edit === 'new' ? 'new' : edit?.id ?? 'none'} initial={edit} onClose={() => setEdit(null)} onSave={put} saving={saveW.isPending} /><ShareDialog objectType="dashboard" objectId={id} open={share} onOpenChange={setShare} /><RecordDialog resource="dashboards" open={rename} onOpenChange={setRename} row={d} fields={['name', 'description']} />
    <Confirm open={!!gone} onOpenChange={(v) => !v && setGone(null)} title={`Remove “${gone?.title || WIDGETS[gone?.type ?? 'text'].label}”?`} body="Only this widget goes. The data it shows stays." action="Remove widget" loading={delW.isPending} onConfirm={() => gone && delW.mutate(gone.id, { onSuccess: () => setGone(null) })} /><Confirm open={drop} onOpenChange={setDrop} title={`Delete “${d.name}”?`} body="You can restore it from the trash." action="Delete dashboard" loading={delD.isPending} onConfirm={() => delD.mutate(id, { onSuccess: () => router.push('/dashboards') })} /></div>
}
