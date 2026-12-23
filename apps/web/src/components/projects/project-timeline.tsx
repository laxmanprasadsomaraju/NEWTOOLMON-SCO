'use client'
import Link from 'next/link'
import { Diamond } from 'lucide-react'
import { useMemo } from 'react'
import { format, parseISO, startOfMonth } from 'date-fns'
import type { Row } from '@/lib/api'
import { cn, iso, shortDate, STATUS } from '@/lib/format'
import { dayIndex, dayList, place, shift } from '@/lib/planner'
import { Empty } from '@/components/ui'
import { SpanBar } from '@/components/planner/span-bar'

export type Bar = { id: string; name: string; start: string | null; end: string | null; color?: string; milestone?: boolean; href?: string; note?: string; row: Row }
/** Months across, one record per line. Bars can be dragged; records without dates are listed so they aren't forgotten. */
export function Timeline({ bars, canEdit, onChange, onOpen, empty }: { bars: Bar[]; canEdit: boolean; onChange: (b: Bar, s: { start: string; end: string }) => void; onOpen: (b: Bar) => void; empty: { title: string; body?: string } }) {
  const dated = bars.filter((b) => b.start || b.end).map((b) => ({ ...b, start: b.start ?? b.end!, end: b.end ?? b.start! })), rest = bars.filter((b) => !b.start && !b.end); const today = iso(new Date())
  const { from, days, unit, months } = useMemo(() => { const all = dated.flatMap((b) => [b.start, b.end]).concat(today).sort(); const from = iso(startOfMonth(parseISO(shift(all[0] ?? today, -7)))), days = Math.max(60, dayIndex(from, shift(all.at(-1) ?? today, 21))); const unit = days > 400 ? 3 : days > 200 ? 5 : days > 100 ? 8 : 12; const months = dayList(from, days).filter((d) => d.endsWith('-01')); return { from, days, unit, months } }, [JSON.stringify(dated.map((b) => [b.start, b.end]))]) // eslint-disable-line react-hooks/exhaustive-deps
  if (!bars.length) return <Empty {...empty} />
  const now = dayIndex(from, today)
  return <div className="card overflow-x-auto"><div className="relative" style={{ width: days * unit + 220, minWidth: '100%' }}>
    <div className="flex h-8 border-b border-line text-xs text-ink-3"><span className="sticky left-0 z-20 w-[220px] shrink-0 border-r border-line bg-surface max-sm:w-[130px]" /><div className="relative flex-1">{months.map((m) => <span key={m} className="absolute top-2 border-l border-line pl-1.5" style={{ left: dayIndex(from, m) * unit }}>{format(parseISO(m), m.slice(5, 7) === '01' || m === months[0] ? 'MMM yyyy' : 'MMM')}</span>)}</div></div>
    {[...dated, ...rest].map((b) => { const p = b.milestone && b.end ? place({ start_date: b.end, end_date: b.end }, from, days) : null; const late = b.end && b.end < today && !['completed', 'cancelled'].includes(b.row.status); return <div key={b.id} data-item={b.id} className="flex h-11 border-b border-line last:border-0"><div className="sticky left-0 z-20 flex w-[220px] shrink-0 flex-col justify-center border-r border-line bg-surface px-3 max-sm:w-[130px]">{b.href ? <Link data-action="projects.project-timeline.open-name" href={b.href} className="truncate text-sm font-medium hover:underline">{b.name}</Link> : <button data-action="projects.project-timeline.open-name-2" className="truncate text-left text-sm font-medium hover:underline" onClick={() => onOpen(b)}>{b.name}</button>}<span className={cn('truncate text-xs text-ink-3', late && 'text-danger')}>{b.end ? (late ? `Was due ${shortDate(b.end)}` : b.note ?? shortDate(b.end)) : 'No dates'}</span></div>
      <div className="relative flex-1">{months.map((m) => <span key={m} aria-hidden className="absolute inset-y-0 border-l border-line/60" style={{ left: dayIndex(from, m) * unit }} />)}<span aria-hidden className="absolute inset-y-0 border-l-2 border-signal/60" style={{ left: now * unit }} />
        {b.milestone && p ? <button data-action="projects.project-timeline.milestone" aria-label={`Milestone ${b.name}, ${shortDate(b.end)}`} onClick={() => onOpen(b)} className="absolute top-3 z-[1] flex items-center gap-1 text-xs" style={{ left: p.at * unit - 4 }}><Diamond className="size-4 fill-[var(--signal)] text-signal" /></button> : b.start && b.end ? <SpanBar span={{ start_date: b.start, end_date: b.end }} from={from} days={days} unit={unit} top={9} disabled={!canEdit} color={b.color ?? STATUS[b.row.status]} label={b.name} onOpen={() => onOpen(b)} onChange={(s) => onChange(b, { start: s.start_date, end: s.end_date })} /> : null}</div></div> })}</div></div>
}
