'use client'
import { Copy, Download, Expand, MoreHorizontal, Pencil, Trash2 } from 'lucide-react'
import { useState } from 'react'
import type { Row } from '@/lib/api'
import { download, fileName, toCsv } from '@/lib/csv'
import { useMe, useSchema } from '@/lib/data'
import { boardIdOf } from '@/lib/fields'
import { cn } from '@/lib/format'
import { useLiveKrs } from '@/lib/live-kr'
import { recordUrl } from '@/lib/record-url'
import { rowsOf } from '@/lib/rows'
import { dashFilter, drillFilter, rangeOf, WIDGETS, type DashFilters, type Result, type Widget } from '@/lib/widgets'
import { both } from '@/lib/filters'
import { Button, Dialog, Menu, Skeleton } from '@/components/ui'
import { WidgetBody } from './body'
import { useWidgetData, type Draft } from './data'
import { DrillDialog, type DrillTarget } from './drill'
import type { Handle } from './grid'
import { titleOf } from './work-views'

/** A widget with live data; also the preview while it is being set up. */
export function LiveWidget({ widget, filters }: { widget: Draft; filters: DashFilters }) {
  const [month, setMonth] = useState(() => new Date()), [drill, setDrill] = useState<DrillTarget | null>(null), q = useWidgetData(widget, filters, month), res = useSchema().data?.resources, week = useMe().data?.org.week_start ?? 1, s = widget.settings
  const goal = widget.type === 'goal' ? (q.data?.data as { key_results?: Row[] } | undefined)?.key_results ?? [] : [], live = useLiveKrs(goal)
  if (q.need) return <p className="grid h-full place-items-center text-sm text-ink-3">{q.need}</p>
  if (q.error && !q.data) return <div className="grid h-full place-content-center justify-items-center gap-2 text-center text-sm text-ink-2"><p className="line-clamp-3">{q.error.message}</p><Button data-action="dashboards.tile.try-again" size="xs" onClick={() => q.refetch()}>Try again</Button></div>
  if (q.reads && !q.data) return <Skeleton className="h-full min-h-8" />
  const src = s.source ?? s.query?.source, single = boardIdOf(src) ? 'item' : res?.find((r) => r.key === src)?.singular ?? ''
  return <><WidgetBody widget={widget} data={q.data?.data} prev={q.data?.prev} fields={q.fields} titleKey={q.titleKey} live={live} month={month} onMonth={setMonth} weekStart={week} open={(r) => recordUrl(single, r.id, res)}
    onDrill={s.query && !s.metric && s.query.source !== 'tasks' ? (raw, label) => { const base = drillFilter(s.query!, raw), f = raw === undefined ? s.query!.filter ?? {} : base; setDrill({ source: s.query!.source, title: raw === undefined ? widget.title : `${widget.title}: ${label}`, filter: both(f, dashFilter(filters, rangeOf(filters, new Date(), week as 1), q.fields, s, s.query!.source).filter) }) } : undefined} /><DrillDialog target={drill} onClose={() => setDrill(null)} /></>
}
export function exportRows(data: unknown): string | null {
  const d = data as Result & { data?: Row[]; items?: Row[]; columns?: { key: string; label: string }[] }
  if (d?.rows && d.columns) { const extra = d.columns.map((c) => (d.rows.some((r) => r[`${c.key}_label`] !== undefined) ? { key: `${c.key}_label`, label: c.label } : c)); return toCsv(extra, d.rows) }
  const rows = d?.items ?? rowsOf(data as Row[]); if (!Array.isArray(rows) || !rows.length) return null
  const flat = rows.map((r) => ({ Name: titleOf(r), ...r._labels, ...Object.fromEntries(Object.entries({ ...r, ...r.cells }).filter(([k, v]) => !k.startsWith('_') && !['id', 'cells', 'computed', 'custom', 'content'].includes(k) && !(r._labels && k in r._labels) && typeof v !== 'object')) })) as Record<string, unknown>[]
  return toCsv([...new Set(flat.flatMap((r) => Object.keys(r)))].map((k) => ({ key: k, label: k })), flat)
}
export function Tile({ widget, filters, handle, onEdit, onCopy, onDelete, editable }: { widget: Widget; filters: DashFilters; handle: Handle | null; onEdit: () => void; onCopy: () => void; onDelete: () => void; editable: boolean }) {
  const [big, setBig] = useState(false), q = useWidgetData(widget, filters, new Date()), title = widget.title || WIDGETS[widget.type]?.label || 'Widget'; const plain = widget.type === 'text' && !widget.title
  const csv = q.data ? exportRows(q.data.data) : null
  if (!WIDGETS[widget.type]) return <div className="card grid size-full place-items-center p-3 text-sm text-ink-3">This widget type isn't available in this version.</div>
  return <section aria-label={title} className="card flex size-full flex-col overflow-hidden"><header {...(handle ?? {})} className={cn('flex h-9 shrink-0 items-center gap-1 pr-1 pl-3', handle?.className)}><h2 className="min-w-0 flex-1 truncate text-sm">{plain ? '' : title}</h2>{q.skipped.length > 0 && <span className="shrink-0 rounded bg-sunken px-1.5 text-2xs text-ink-3" title={`This data has no ${q.skipped.join(' or ')} to filter by`}>Not filtered by {q.skipped.join(', ')}</span>}
    <Menu align="end" trigger={<button data-action="dashboards.tile.options-for" aria-label={`Options for ${title}`} className="no-print grid size-7 place-items-center rounded-md text-ink-3 opacity-0 group-hover/tile:opacity-100 hover:bg-hover hover:text-ink focus-visible:opacity-100 data-[state=open]:opacity-100 max-md:opacity-100"><MoreHorizontal className="size-4" /></button>} items={[editable && { act: 'dashboards.tile.edit', label: 'Edit', icon: Pencil, onSelect: onEdit }, { act: 'dashboards.tile.open-larger', label: 'Open larger', icon: Expand, onSelect: () => setBig(true) }, csv !== null && { act: 'dashboards.tile.export-csv', label: 'Export CSV', icon: Download, onSelect: () => download(`${fileName(title)}.csv`, csv, 'text/csv') }, editable && { act: 'dashboards.tile.duplicate', label: 'Duplicate', icon: Copy, onSelect: onCopy }, editable && { act: 'dashboards.tile.remove', label: 'Remove', icon: Trash2, danger: true, onSelect: onDelete }]} /></header>
    <div className="min-h-0 flex-1 px-3 pb-3"><LiveWidget widget={{ ...widget, title }} filters={filters} /></div><Dialog data-action="dashboards.tile.dialog" open={big} onOpenChange={setBig} title={title} size="xl"><div className="h-[66vh]">{big && <LiveWidget widget={{ ...widget, title }} filters={filters} />}</div></Dialog></section>
}
