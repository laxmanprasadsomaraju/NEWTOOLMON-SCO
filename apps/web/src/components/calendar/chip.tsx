'use client'
import { Check, Clock } from 'lucide-react'
import { forwardRef, type ComponentProps, type CSSProperties } from 'react'
import { colorOf, isAllDay, time, type Block } from '@/lib/calendar'
import { cn, hm } from '@/lib/format'

export const look = (b: Block) => (b.kind === 'busy' ? 'busy' : b.tentative || b.kind === 'planned' ? 'dashed' : b.kind === 'time' ? 'solid' : undefined)
export const says = (b: Block, tz: string, who?: string) => [who, b.title, isAllDay(b) ? (b.minutes ? hm(b.minutes) : '') : `${time(b.start!, tz)} to ${time(b.end!, tz)}`, b.tentative && 'not certain yet', b.suggestion && 'not logged yet', b.logged && 'logged'].filter(Boolean).join(', ')
/** A block as one line: in a month, in the row for whole days, in the list. */
export const Chip = forwardRef<HTMLButtonElement, ComponentProps<'button'> & { b: Block; tz: string; clock?: boolean; /** It began the day before. */ later?: boolean }>(function Chip({ b, tz, clock, later, className, style, ...p }, ref) {
  return <button data-action="calendar.chip.open-title" ref={ref} type="button" data-item={b.id} data-look={look(b)} aria-label={says(b, tz)} {...p} className={cn('cal flex h-5 min-w-0 items-center gap-1 overflow-hidden px-2 text-left text-xs select-none', className)} style={{ '--c': colorOf(b), ...style } as CSSProperties}>{clock && !isAllDay(b) && <span data-clock className="shrink-0 opacity-75">{later ? `until ${time(b.end!, tz)}` : time(b.start!, tz)}</span>}<span className="min-w-0 truncate font-medium">{b.title}</span>{b.untimed && b.minutes ? <span className="shrink-0 opacity-75">{hm(b.minutes)}</span> : null}{b.suggestion ? <Clock aria-hidden className="ml-auto size-3 shrink-0 opacity-70" /> : b.logged ? <Check aria-hidden className="ml-auto size-3 shrink-0" /> : null}</button>
})
