'use client'
import { Copy, Download, Expand, Filter as FilterIcon, FilterX, ImageDown, ListTree, MoreHorizontal, Pencil, Trash2 } from 'lucide-react'
import { useContext, useRef, useState } from 'react'
import { toast } from 'sonner'
import type { Row } from '@/lib/api'
import { download, fileName, toCsv } from '@/lib/csv'
import { useMe, useSchema } from '@/lib/data'
import type { Drill } from '@/lib/drill'
import { cn, human } from '@/lib/format'
import { useLiveKrs } from '@/lib/live-kr'
import { recordUrl } from '@/lib/record-url'
import { rowsOf } from '@/lib/rows'
import { savePng } from '@/lib/picture'
import { WIDGETS, type DashFilters, type Result, type Widget } from '@/lib/widgets'
import type { Datum } from '@/components/charts'
import { DrillDrawer } from '@/components/reports/drill'
import { Button, Dialog, Menu, MenuAt, Skeleton, Tip, type MenuItem } from '@/components/ui'
import { WidgetBody } from './body'
import { OnDashboard, useWidgetData, type Draft } from './data'
import type { Handle } from './grid'
import { titleOf, type ReportData } from './work-views'

/** A widget with live data; also the preview while it is being set up. */
export function LiveWidget({ widget, filters }: { widget: Draft; filters: DashFilters }) {
  const [month, setMonth] = useState(() => new Date()), [open, setOpen] = useState<Drill | null>(null), [menu, setMenu] = useState<{ at: { x: number; y: number }; items: MenuItem[] } | null>(null), at = useRef({ x: 0, y: 0 }), { cross } = useContext(OnDashboard)
  const q = useWidgetData(widget, filters, month), res = useSchema().data?.resources, week = useMe().data?.org.week_start ?? 1, s = widget.settings, ask = q.data?.ask, title = widget.title || WIDGETS[widget.type].label
  const goal = widget.type === 'goal' ? (q.data?.data as { key_results?: Row[] } | undefined)?.key_results ?? [] : [], live = useLiveKrs(goal)
  if (q.need) return <p className="grid h-full place-items-center text-sm text-ink-3">{q.need}</p>
  if (q.error && !q.data) return <div className="grid h-full place-content-center justify-items-center gap-2 text-center text-sm text-ink-2"><p className="line-clamp-3">{q.error.message}</p><Button data-action="dashboards.tile.try-again" size="xs" onClick={() => q.refetch()}>Try again</Button></div>
  if (q.reads && !q.data) return <Skeleton className="h-full min-h-8" />
  /** Opens the records at once, or asks first when the click could also narrow the rest of the page. */
  const show = (d: Drill, narrow: { label: string; go: () => void }[]) => (cross && narrow.length ? setMenu({ at: at.current, items: [{ act: 'dashboards.tile.see-records', label: 'See the records', icon: ListTree, onSelect: () => setOpen(d) }, ...narrow.map((n) => ({ act: 'dashboards.tile.filter-the-page', label: `Filter the page: ${n.label}`, icon: FilterIcon, onSelect: n.go }))] }) : setOpen(d))
  const onDrill = ask && 'query' in ask ? (steps: { raw: unknown; label: string }[]) => {
    const { group_by, limit: _l, sort: _s, ...query } = ask.query, groups = (group_by ?? []) as { field: string; bucket?: string }[], path = steps.map((x, i) => ({ field: groups[i]!.field, ...(groups[i]!.bucket && { bucket: groups[i]!.bucket }), value: x.raw ?? null }))
    show({ ask: { query }, title: steps.length ? `${title}: ${steps.map((x) => x.label).join(', ')}` : title, path }, steps.map((x, i) => ({ label: x.label, go: () => cross!({ key: `${widget.id ?? 'w'}-${groups[i]!.field}`, source: query.source, ...path[i]!, label: x.label, from: widget.id }) })))
  } : undefined
  const onReport = ask && 'report' in ask ? (column: string, row?: Datum) => { const data = q.data!.data as ReportData, name = data.columns.find((c) => c.key === column)?.label ?? column, by = ask.report === 'targets' ? 'target' : ask.group_by ?? ''; setOpen({ ask: { ...ask, column }, title: `${title}: ${name}`, path: row ? [{ field: by, value: row.id ?? null }] : [] }) } : undefined
  return <div className="h-full min-h-0" onPointerDownCapture={(e) => { at.current = { x: e.clientX, y: e.clientY } }} onKeyDownCapture={(e) => { const r = (e.target as HTMLElement).getBoundingClientRect(); at.current = { x: r.left + r.width / 2, y: r.bottom } }}><WidgetBody widget={widget} data={q.data?.data} prev={q.data?.before} trend={q.data?.trend} fields={q.fields} titleKey={q.titleKey} live={live} month={month} onMonth={setMonth} weekStart={week} onDrill={onDrill} onReport={onReport} open={(r) => (r._record ? recordUrl(r._record.type, r._record.id, res) : null)} />
    <MenuAt at={menu?.at ?? null} items={menu?.items ?? []} onClose={() => setMenu(null)} />{open && <DrillDrawer start={open} onClose={() => setOpen(null)} />}</div>
}
export function exportRows(data: unknown): string | null {
  const d = data as Result & { data?: Row[]; items?: Row[]; columns?: { key: string; label: string }[] }
  if (d?.rows && d.columns) { const extra = d.columns.map((c) => (d.rows.some((r) => r[`${c.key}_label`] !== undefined) ? { key: `${c.key}_label`, label: c.label } : c)); return toCsv(extra, d.rows) }
  const rows = d?.items ?? rowsOf(data as Row[]); if (!Array.isArray(rows) || !rows.length) return null
  const flat = rows.map((r) => ({ Name: titleOf(r), ...r._labels, ...Object.fromEntries(Object.entries({ ...r, ...r.cells }).filter(([k, v]) => !k.startsWith('_') && !['id', 'cells', 'computed', 'custom', 'content'].includes(k) && !(r._labels && k in r._labels) && typeof v !== 'object')) })) as Record<string, unknown>[]
  return toCsv([...new Set(flat.flatMap((r) => Object.keys(r)))].map((k) => ({ key: k, label: k })), flat)
}
export function Tile({ widget, filters, handle, onEdit, onCopy, onDelete, editable }: { widget: Widget; filters: DashFilters; handle: Handle | null; onEdit: () => void; onCopy: () => void; onDelete: () => void; editable: boolean }) {
  const [big, setBig] = useState(false), body = useRef<HTMLDivElement>(null), q = useWidgetData(widget, filters, new Date()), title = widget.title || WIDGETS[widget.type]?.label || 'Widget'; const plain = widget.type === 'text' && !widget.title, heading = plain && widget.h < 2
  const csv = q.data ? exportRows(q.data.data) : null
  if (!WIDGETS[widget.type]) return <div className="card grid size-full place-items-center p-3 text-sm text-ink-3">This widget type isn't available in this version.</div>
  return <section aria-label={title} className={cn('flex size-full flex-col overflow-hidden', !heading && 'card')}><header {...(handle ?? {})} className={cn(heading && '-mb-4 opacity-0 group-focus-within/tile:opacity-100 group-hover/tile:opacity-100', 'flex h-9 shrink-0 items-center gap-1 pr-1 pl-3', handle?.className)}><h2 className="min-w-0 flex-1 truncate text-sm">{plain ? '' : title}</h2>{(q.skipped.length > 0 || q.applied.length > 0) && <Tip label={<>{q.applied.length > 0 && <span className="block">Filtered by {q.applied.map((x) => `${x.label.toLowerCase()}${x.field ? ` (${human(x.field).toLowerCase()})` : ''}`).join(', ')}</span>}{q.skipped.length > 0 && <span className="block">Not filtered by {q.skipped.join(', ')}</span>}</>}><span tabIndex={0} role="note" aria-label={[q.applied.length > 0 && `Filtered by ${q.applied.map((x) => x.label.toLowerCase()).join(', ')}`, q.skipped.length > 0 && `Not filtered by ${q.skipped.join(', ')}`].filter(Boolean).join('. ')} className="no-print flex h-5 shrink-0 items-center gap-1 rounded text-2xs text-ink-3">{q.skipped.length > 0 ? <><FilterX className="size-3.5" />{q.skipped.length === 1 && <span className="max-w-28 truncate max-sm:hidden">Not by {q.skipped[0]}</span>}</> : <FilterIcon className="size-3" />}</span></Tip>}
    <Menu align="end" trigger={<button data-action="dashboards.tile.options-for" aria-label={`Options for ${title}`} className="no-print grid size-7 place-items-center rounded-md text-ink-3 opacity-0 group-hover/tile:opacity-100 hover:bg-hover hover:text-ink focus-visible:opacity-100 data-[state=open]:opacity-100 max-md:opacity-100"><MoreHorizontal className="size-4" /></button>} items={[editable && { act: 'dashboards.tile.edit', label: 'Edit', icon: Pencil, onSelect: onEdit }, { act: 'dashboards.tile.open-larger', label: 'Open larger', icon: Expand, onSelect: () => setBig(true) }, csv !== null && { act: 'dashboards.tile.export-csv', label: 'Export CSV', icon: Download, onSelect: () => download(`${fileName(title)}.csv`, csv, 'text/csv') }, !plain && { act: 'dashboards.tile.save-as-picture', label: 'Save as a picture', icon: ImageDown, onSelect: () => void savePng(body.current!, title).catch(() => toast.error("The picture couldn't be made")) }, editable && { act: 'dashboards.tile.duplicate', label: 'Duplicate', icon: Copy, onSelect: onCopy }, editable && { act: 'dashboards.tile.remove', label: 'Remove', icon: Trash2, danger: true, onSelect: onDelete }]} /></header>
    <div ref={body} className={cn('min-h-0 flex-1', heading ? 'px-1' : 'px-3 pb-3')}><LiveWidget widget={{ ...widget, title }} filters={filters} /></div><Dialog data-action="dashboards.tile.dialog" open={big} onOpenChange={setBig} title={title} size="xl"><div className="h-[66vh]">{big && <LiveWidget widget={{ ...widget, title }} filters={filters} />}</div></Dialog></section>
}
