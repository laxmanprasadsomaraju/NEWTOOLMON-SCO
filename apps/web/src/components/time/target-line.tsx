import { cn, hm, num } from '@/lib/format'
/** Billable time against somebody's own target. Without one, or before its first working day, there is nothing to say. */
export type Target = { pct: number; minutes: number; billable_minutes: number; left_minutes: number; via: string[]; role_known: boolean } | null
export function TargetLine({ of: t, className }: { of?: Target; className?: string }) {
  if (!t || t.minutes <= 0) return null; const met = t.left_minutes <= 0
  return <span className={cn('text-ink-2', className)} title={`The target is ${num(t.pct, 1)} % of the available time${t.role_known ? '' : '. Which role counted then isn’t known, so today’s is used'}`}><b className={cn('font-semibold', met ? 'text-ok' : 'text-ink')}>{hm(t.billable_minutes) || '0:00'}</b> of {hm(t.minutes)} billable</span>
}
