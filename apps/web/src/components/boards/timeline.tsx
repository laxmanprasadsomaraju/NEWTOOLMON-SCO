'use client'
import { useVirtualizer } from '@tanstack/react-virtual'
import { useMemo } from 'react'
import { isDone, spanOf, spanPatch } from '@/lib/boards/cells'
import { addDays, dayNum, packLanes, type DateRange } from '@/lib/boards/dates'
import { axisFor, barOf } from '@/lib/boards/gantt'
import { sectionsOf } from '@/lib/boards/rows'
import type { Item } from '@/lib/boards/types'
import { cn } from '@/lib/format'
import { Button } from '@/components/ui'
import { barStyle, datesOf, DateTools, useBarColor } from './calendar'
import { useBoard } from './context'
import { AXIS_H, AxisGrid, AxisHead, useBarDrag, useCentre, ZoomPick, zoomOf } from './time-axis'
import { NeedsColumn, NothingHere, type ViewProps } from './view-bits'

const LANE = 28, dateText = (r: DateRange) => (r.start === r.end ? r.start : `${r.start} to ${r.end}`)
export const TimelineTools = ({ v }: Pick<ViewProps, 'v'>) => <><DateTools v={v} /><ZoomPick v={v} /></>
/** One row per group (or per person, status…); overlapping items stack in lanes. */
export function Timeline({ v, items, by }: ViewProps) {
  const { columns, groups, names, can, shared, act, openItem, weekStart, board } = useBoard(), { start, end } = datesOf(v, columns), color = useBarColor(v), zoom = zoomOf(v.s.scale), left = typeof window !== 'undefined' && window.innerWidth < 640 ? 120 : 220
  const bars = useMemo(() => items.flatMap((i) => { const s = spanOf(i, start, end); return s ? [{ i, ...s }] : [] }), [items, start, end]), axis = useMemo(() => axisFor(bars, zoom, undefined, weekStart), [bars, zoom, weekStart]), { ref, centre } = useCentre(axis, bars.length > 0)
  const save = (i: Item, r: DateRange) => void act.edit([{ item: i, patch: { cells: spanPatch(i, r, start!, end) } }], 'Reschedule').then((ok) => { if (ok) void act.refresh() }), edit = can.items && !shared, { drag, begin, moved } = useBarDrag(axis, edit, save)
  const rows = useMemo(() => { const span = new Map(bars.map((b) => [b.i.id, b])); return sectionsOf(items, groups, by, names, true).map((s) => ({ s, ...packLanes(s.items.flatMap((i) => { const b = span.get(i.id); if (!b) return []; const w = barOf(axis, b).w; return [{ i, real: b, start: b.start, end: w > 60 ? b.end : addDays(b.end, Math.ceil((Math.min(i.name.length, 40) * 6.6 + 14) / axis.dayWidth)) }] })) })).filter((r) => r.lanes.length) }, [items, bars, groups, by, names, axis])
  const virt = useVirtualizer({ count: rows.length, getScrollElement: () => ref.current, estimateSize: (i) => Math.max(44, rows[i]!.count * LANE + 12), getItemKey: (i) => rows[i]!.s.key, overscan: 4, scrollMargin: AXIS_H })
  if (!start) return <NeedsColumn type="timeline" title="No dates to show" body="A timeline needs a date or timeline column." />; if (!items.length) return <NothingHere v={v} />
  const width = axis.days * axis.dayWidth, missing = items.length - bars.length, h = virt.getTotalSize()
  return <div className="flex h-full flex-col"><div ref={ref} data-scroll className={cn('min-h-0 flex-1 overflow-auto border-t border-line', drag && 'cursor-grabbing select-none')}><AxisHead axis={axis} left={left} weekStart={weekStart} label={by?.name ?? 'Group'} /><div className="relative" style={{ height: h, width: left + width }}><div className="absolute top-0" style={{ left }}><AxisGrid axis={axis} height={h} weekStart={weekStart} /></div>
    {virt.getVirtualItems().map((x) => { const r = rows[x.index]!; return <section key={r.s.key} aria-label={r.s.label} style={{ top: x.start - AXIS_H, height: x.size, width: left + width }} className="absolute left-0 flex border-b border-line"><h3 style={{ width: left }} className="sticky left-0 z-10 flex shrink-0 items-start gap-2 border-r border-line bg-surface px-3 py-2.5 text-sm font-medium"><span aria-hidden className="mt-1 size-2.5 shrink-0 rounded-sm" style={{ background: r.s.color }} /><span className="line-clamp-2">{r.s.label}</span><span className="ml-auto text-xs font-normal text-ink-3">{r.lanes.length}</span></h3>
      <div className="relative flex-1">{r.lanes.filter((l) => dayNum(l.item.real.end) >= axis.from && dayNum(l.item.start) < axis.from + axis.days).map((l) => { const b = l.item.real, range = drag?.id === b.i.id ? drag.range : b, p = barOf(axis, range); return <div key={b.i.id} data-item={b.i.id} className="absolute" style={{ left: p.x, width: p.w, top: 6 + l.lane * LANE, height: LANE - 4 }}><button data-action="boards.timeline.open-name" title={`${b.i.name}, ${dateText(range)}`} onPointerDown={(e) => begin(e, b.i, 'move', b)} onClick={() => { if (!moved.current) openItem(b.i.id) }} onKeyDown={(e) => { const n = { ArrowLeft: -1, ArrowRight: 1 }[e.key]; if (n && e.altKey && edit) { e.preventDefault(); save(b.i, e.shiftKey ? { start: b.start, end: addDays(b.end, Math.max(n, dayNum(b.start) - dayNum(b.end))) } : { start: addDays(b.start, n), end: addDays(b.end, n) }) } }} style={barStyle(color(b.i))} className={cn('flex h-full w-full items-center overflow-visible rounded-md border px-1.5 text-left text-xs font-medium whitespace-nowrap', edit && 'cursor-grab', isDone(b.i, columns) && 'opacity-70')}><span className={cn(p.w > 60 ? 'truncate' : 'pointer-events-none absolute left-full max-w-68 truncate pl-1.5 text-ink-2')}>{b.i.name}</span></button>{edit && <><span aria-hidden onPointerDown={(e) => begin(e, b.i, 'start', b)} className="absolute inset-y-0 left-0 w-1.5 cursor-ew-resize" /><span aria-hidden onPointerDown={(e) => begin(e, b.i, 'end', b)} className="absolute inset-y-0 right-0 w-1.5 cursor-ew-resize" /></>}</div> })}</div></section> })}</div></div>
    <div className="flex items-center gap-3 border-t border-line px-4 py-1.5 text-xs text-ink-3"><Button data-action="boards.timeline.today" size="xs" onClick={centre}>Today</Button>{missing > 0 && <span>{missing} {missing === 1 ? board.item_name.toLowerCase() : `${board.item_name.toLowerCase()}s`} without dates not shown</span>}</div></div>
}
