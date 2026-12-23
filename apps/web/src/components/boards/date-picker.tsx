'use client'
import { ChevronLeft, ChevronRight } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { addDays, addMonths, fmtDay, monthGrid, parseDate, startOfMonth, today, type DateRange } from '@/lib/boards/dates'
import { cn } from '@/lib/format'
import { Button, Input } from '@/components/ui'

/** Month calendar for one day or a range. Arrow keys move by day and week, Page Up/Down by month. */
export function Calendar({ value, onPick, weekStart = 1, preview }: { value: DateRange | null; onPick: (d: string) => void; weekStart?: number; preview?: string | null }) {
  const now = today(), [at, setAt] = useState(value?.start ?? now), [hover, setHover] = useState<string | null>(null), grid = useRef<HTMLDivElement>(null), move = useRef(false), start = value?.start
  useEffect(() => { if (start) setAt(start) }, [start])
  useEffect(() => { if (move.current) { move.current = false; grid.current?.querySelector<HTMLElement>(`[data-day="${at}"]`)?.focus() } }, [at])
  const weeks = monthGrid(at, weekStart), month = at.slice(0, 7), to = preview && hover && hover >= preview ? hover : value?.end, from = preview ?? value?.start
  const key = (e: React.KeyboardEvent) => { const d = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[e.key]; const n = d ? addDays(at, d) : e.key === 'PageUp' ? addMonths(at, -1) : e.key === 'PageDown' ? addMonths(at, 1) : null; if (n) { e.preventDefault(); move.current = true; setAt(n) } }
  return <div className="w-61"><div className="mb-1 flex items-center"><span aria-live="polite" className="flex-1 pl-1.5 text-sm font-semibold">{fmtDay(startOfMonth(at), { month: 'long', year: 'numeric' })}</span><Button data-action="boards.date-picker.previous-month" size="icon" variant="ghost" aria-label="Previous month" icon={ChevronLeft} onClick={() => setAt(addMonths(startOfMonth(at), -1))} /><Button data-action="boards.date-picker.next-month" size="icon" variant="ghost" aria-label="Next month" icon={ChevronRight} onClick={() => setAt(addMonths(startOfMonth(at), 1))} /></div>
    <div ref={grid} role="grid" aria-label="Calendar" onKeyDown={key} onMouseLeave={() => setHover(null)}><div role="row" className="grid grid-cols-7 text-center text-2xs text-ink-3">{weeks[0]!.map((d) => <span role="columnheader" key={d} className="py-1">{fmtDay(d, { weekday: 'narrow' })}</span>)}</div>
      {weeks.map((w) => <div role="row" key={w[0]} className="grid grid-cols-7">{w.map((d) => { const edge = d === from || d === to, inside = !!from && !!to && d > from && d < to; return <span role="gridcell" aria-selected={edge || inside} key={d} data-item={d} className={cn('py-px', inside && 'bg-accent-soft', from && to && from !== to && d === from && 'rounded-l-md bg-accent-soft', from && to && from !== to && d === to && 'rounded-r-md bg-accent-soft')}><button data-action="boards.date-picker.pick" type="button" data-day={d} tabIndex={d === at ? 0 : -1} aria-label={fmtDay(d, { dateStyle: 'full' })} aria-current={d === now ? 'date' : undefined} onMouseEnter={() => setHover(d)} onClick={() => onPick(d)} className={cn('grid h-8 w-full place-items-center rounded-md text-sm hover:bg-hover', !d.startsWith(month) && 'text-ink-3', d === now && 'font-bold text-accent', edge && 'bg-accent text-on-accent! hover:bg-accent-hover')}>{Number(d.slice(8))}</button></span> })}</div>)}</div></div>
}
/** Text field that understands "tomorrow", "+3d" and local date formats, and commits on Enter or blur. */
export function DateInput({ value, onChange, label, autoFocus }: { value?: string | null; onChange: (d: string | null) => void; label: string; autoFocus?: boolean }) {
  const show = (v?: string | null) => (v ? fmtDay(v, { day: 'numeric', month: 'short', year: 'numeric' }) : ''), [t, setT] = useState(show(value)), [bad, setBad] = useState(false)
  useEffect(() => { setT(show(value)); setBad(false) }, [value])
  const commit = () => { if (t === show(value)) return; if (!t.trim()) { onChange(null); return } const d = parseDate(t); if (d) onChange(d); else setBad(true) }
  return <Input data-action="boards.date-picker.bad" autoFocus={autoFocus} aria-label={label} aria-invalid={bad} placeholder={label} value={t} onFocus={(e) => e.target.select()} onChange={(e) => { setT(e.target.value); setBad(false) }} onBlur={commit} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); commit() } }} className="h-8 text-sm" />
}
