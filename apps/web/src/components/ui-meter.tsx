import { cn, pct } from '@/lib/format'
/** How much of something agreed is used. */
export function Meter({ value, label, warnAt = 80 }: { value: number; label: string; warnAt?: number }) {
  return <div role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.min(100, Math.round(value))} aria-valuetext={pct(value, 0)} className="h-2 overflow-hidden rounded-full bg-sunken"><div className={cn('h-full rounded-full', value > 100 ? 'bg-danger' : value >= warnAt ? 'bg-warn' : 'bg-ink')} style={{ width: `${Math.min(100, Math.max(0, value))}%` }} /></div>
}
