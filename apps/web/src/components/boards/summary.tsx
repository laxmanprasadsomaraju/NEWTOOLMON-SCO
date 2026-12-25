'use client'
import { useMemo } from 'react'
import { summarize } from '@/lib/boards/aggregate'
import { fmtDate, fmtNumber } from '@/lib/boards/cells'
import type { Column, Item } from '@/lib/boards/types'
import { cn, hm } from '@/lib/format'
import { Tip } from '@/components/ui'
import { People } from './cell-view'

/** Coloured share of each label; hover for counts. */
export function Battery({ parts, total, className }: { parts: { id: string; label: string; color: string; count: number }[]; total: number; className?: string }) {
  return <span className={cn('flex h-5 w-full gap-px overflow-hidden rounded', className)} role="img" aria-label={parts.map((p) => `${p.label} ${p.count}`).join(', ')}>{parts.map((p) => <Tip key={p.id} label={`${p.label}: ${p.count} of ${total} (${Math.round((p.count / total) * 100)}%)`}><span className="h-full" style={{ width: `${(p.count / total) * 100}%`, background: `color-mix(in oklab, ${p.color} 78%, var(--surface))` }} /></Tip>)}</span>
}
const HOW = { sum: 'sum', avg: 'avg', min: 'min', max: 'max', median: 'median', count: 'count', filled: 'filled', empty: 'empty', unique: 'different', percent_filled: 'filled', none: '' }
export function SummaryCell({ col, items }: { col: Column; items: Item[] }) {
  const s = useMemo(() => summarize(col, items), [col, items]); if (!s) return null
  if (s.kind === 'battery') return <Battery parts={s.parts} total={s.total} />
  if (s.kind === 'people') return <People value={s.people} size={20} />
  if (s.kind === 'ratio') return <span className="text-xs text-ink-2">{s.done}/{s.total}</span>
  if (s.kind === 'range') return <span className="truncate text-xs text-ink-2" title={`${s.days} days`}>{fmtDate(s.start)}{s.end !== s.start && ` – ${fmtDate(s.end)}`}</span>
  if (['filled', 'empty', 'unique', 'percent_filled'].includes(s.how)) return <span className="flex min-w-0 flex-col items-end leading-tight"><span className="text-xs font-semibold">{s.value}{s.how === 'percent_filled' && '%'}</span><span className="text-[10px] text-ink-3">{HOW[s.how]}</span></span>
  return <span className="flex min-w-0 flex-col items-end leading-tight"><span className="max-w-full truncate text-xs font-semibold">{col.type === 'time_tracking' ? hm(s.value) : fmtNumber(s.value, col.type === 'number' ? col.settings : { ...col.settings, decimals: s.how === 'avg' ? 1 : undefined, unit: col.type === 'progress' ? '%' : col.settings.unit })}</span><span className="text-[10px] text-ink-3">{HOW[s.how]}</span></span>
}
