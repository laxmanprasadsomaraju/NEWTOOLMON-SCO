'use client'
/** The scrolling day axis shared by Timeline, Gantt and Workload. */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { dragRange, fromDayNum, today, type DateRange } from '@/lib/boards/dates'
import { isWeekend, ticks, xOf, type Axis, type Zoom } from '@/lib/boards/gantt'
import type { Item } from '@/lib/boards/types'
import { cn } from '@/lib/format'
import { Button } from '@/components/ui'
import type { ViewState } from './view-state'

export const AXIS_H = 48
const ZOOMS: Zoom[] = ['day', 'week', 'month', 'quarter'], NAMES = { day: 'Day', week: 'Week', month: 'Month', quarter: 'Quarter' }
export const zoomOf = (s?: string): Zoom => (ZOOMS.includes(s as Zoom) ? (s as Zoom) : 'week')
export const ZoomPick = ({ v }: { v: ViewState }) => <div role="group" aria-label="Zoom" className="flex">{ZOOMS.map((z) => <Button data-action="boards.time-axis.scale" key={z} data-item={z} variant="ghost" aria-pressed={zoomOf(v.s.scale) === z} className={cn('px-2', zoomOf(v.s.scale) === z && 'bg-accent-soft text-accent-ink')} onClick={() => v.keep({ scale: z })}>{NAMES[z]}</Button>)}</div>
export function AxisHead({ axis, left, label, weekStart }: { axis: Axis; left: number; label: ReactNode; weekStart: number }) {
  const t = useMemo(() => ticks(axis, weekStart), [axis, weekStart]), now = today()
  return <div className="sticky top-0 z-20 flex border-b border-line bg-bg" style={{ height: AXIS_H, width: left + axis.days * axis.dayWidth }}><div style={{ width: left }} className="sticky left-0 z-10 flex shrink-0 items-end border-r border-line bg-bg px-3 pb-1.5 text-xs font-medium text-ink-2">{label}</div>
    <div className="relative flex-1" aria-hidden>{t.major.map((x) => <span key={x.key} style={{ left: x.x, width: x.w }} className="absolute top-0 h-6 border-l border-line text-xs font-medium"><span className="sticky px-1.5 leading-6 whitespace-nowrap" style={{ left: left + 2 }}>{x.w > 50 && x.label}</span></span>)}{t.minor.map((x) => <span key={x.key} style={{ left: x.x, width: x.w }} className={cn('absolute top-6 h-6 overflow-hidden border-l border-line/60 text-center text-2xs leading-6 whitespace-nowrap text-ink-3', x.key === now && axis.zoom === 'day' && 'font-semibold text-accent')}>{x.w > 24 && x.label}</span>)}</div></div>
}
export function AxisGrid({ axis, height, weekStart }: { axis: Axis; height: number; weekStart: number }) {
  const t = useMemo(() => ticks(axis, weekStart), [axis, weekStart]), off = useMemo(() => (axis.zoom === 'day' || axis.zoom === 'week' ? Array.from({ length: axis.days }, (_, i) => i).filter((i) => isWeekend(fromDayNum(axis.from + i))) : []), [axis])
  return <svg aria-hidden className="pointer-events-none absolute top-0 left-0" width={axis.days * axis.dayWidth} height={height}><path d={off.map((i) => `M${i * axis.dayWidth} 0h${axis.dayWidth}v${height}h${-axis.dayWidth}z`).join('')} fill="var(--sunken)" opacity=".7" /><path d={t.minor.map((x) => `M${Math.round(x.x) + 0.5} 0V${height}`).join('')} stroke="var(--line)" opacity=".6" /><path d={`M${xOf(axis, today()) + axis.dayWidth / 2} 0V${height}`} stroke="var(--danger)" strokeWidth="1.5" /></svg>
}
/** Scrolls today near the left third, first time and on demand. */
export function useCentre(axis: Axis, ready: boolean) {
  const ref = useRef<HTMLDivElement>(null), go = useCallback(() => { const e = ref.current; if (e) e.scrollLeft = Math.max(0, xOf(axis, today()) - e.clientWidth / 4) }, [axis]), key = `${axis.zoom}|${axis.from}|${ready}`, last = useRef('')
  useEffect(() => { if (last.current !== key && ready) { last.current = key; go() } }, [key, ready, go]); return { ref, centre: go }
}
export type BarDrag = { id: string; mode: 'move' | 'start' | 'end'; range: DateRange }
/** Pointer dragging of bars in whole days. `moved` tells the click that follows to do nothing. */
export function useBarDrag(axis: Axis, enabled: boolean, save: (i: Item, r: DateRange) => void) {
  const [drag, setDrag] = useState<BarDrag | null>(null), moved = useRef(false)
  const begin = (e: React.PointerEvent, item: Item, mode: BarDrag['mode'], base: DateRange) => {
    if (!enabled || e.button !== 0 || e.pointerType === 'touch' || item.id.startsWith('tmp-')) return; e.preventDefault(); e.stopPropagation(); const x0 = e.clientX, el = (e.currentTarget as HTMLElement).closest<HTMLElement>('[data-scroll]'), s0 = el?.scrollLeft ?? 0; let cur = base; moved.current = false
    const move = (ev: PointerEvent) => { const dx = ev.clientX - x0 + (el?.scrollLeft ?? 0) - s0; if (!moved.current && Math.abs(dx) < 4) return; moved.current = true; cur = dragRange(base, mode, Math.round(dx / axis.dayWidth)); setDrag({ id: item.id, mode, range: cur }) }
    const stop = (keep: boolean) => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up); window.removeEventListener('keydown', esc); setDrag(null); if (keep && moved.current && (cur.start !== base.start || cur.end !== base.end)) save(item, cur) }, up = () => stop(true), esc = (k: KeyboardEvent) => { if (k.key === 'Escape') stop(false) }
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', up); window.addEventListener('keydown', esc)
  }
  return { drag, begin, moved }
}
