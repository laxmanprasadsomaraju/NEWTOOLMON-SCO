'use client'
import type { Row } from '@/lib/api'
import { elapsed } from '@/lib/goals'
import { cn, pct, STATUS } from '@/lib/format'
import { useFormat } from '@/components/charts'
/** Progress with a tick for how much of the goal's time has passed, so being behind is visible at a glance. */
export function GoalBar({ goal, value, className }: { goal: Row; value: number | null; className?: string }) {
  const time = goal.status === 'done' ? null : elapsed(goal.start_date, goal.due_date)
  if (value === null) return <span className={cn('text-xs text-ink-3', className)}>No key results</span>
  const now = Math.round(value * 100)
  return <span className={cn('flex items-center gap-2', className)} title={time === null ? undefined : `${pct(time * 100, 0)} of the time has passed`}><span role="meter" aria-label={`${goal.name} progress${time === null ? '' : `, with ${Math.round(time * 100)}% of the time gone`}`} aria-valuenow={now} aria-valuemin={0} aria-valuemax={100} className="relative h-1.5 min-w-12 flex-1 rounded-full bg-sunken"><span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${now}%`, background: STATUS[goal.status] ?? 'var(--accent)' }} />{time !== null && <span aria-hidden className="absolute -inset-y-1 w-0.5 rounded bg-ink-2" style={{ left: `calc(${time * 100}% - 1px)` }} />}</span><span className="w-9 text-right text-xs font-medium">{pct(now, 0)}</span></span>
}
export function useKrText() { const fmt = useFormat(); return (k: Row, v: unknown) => (k.kind === 'boolean' ? (Number(v) >= (Number(k.target_value) || 1) ? 'Done' : 'Not yet') : fmt(Number(v ?? 0), k.kind === 'currency' ? 'money' : k.kind === 'percent' || k.kind === 'items' ? 'percent' : 'number')) }
