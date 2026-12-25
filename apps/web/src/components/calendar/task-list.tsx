'use client'
import { CalendarPlus, GripVertical } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useState, type PointerEvent as RPointer } from 'react'
import { createPortal } from 'react-dom'
import { api } from '@/lib/api'
import { SNAP, hhmm, instant, minutesOf, relative, snap, time, zoneName } from '@/lib/calendar'
import { useAction } from '@/lib/data'
import { cn, hm, parseDuration, shortDate } from '@/lib/format'
import { Button, Dialog, Empty, ErrorState, FormField, Input, SearchInput } from '@/components/ui'
import { Rows } from '@/components/business'
import { HOUR } from './time-grid'
import { TOUCHED, useTasks, type Task } from './use-calendar'

export type Drop = { date: string; /** Minutes since midnight; none when dropped on a whole day. */ min?: number }
/** Where the pointer is over a calendar: its day, and the time when the view has hours. */
function under(x: number, y: number, root: HTMLElement | null): Drop | null {
  const here = document.elementsFromPoint(x, y).filter((e) => root?.contains(e)); const near = (q: string) => here.map((e) => e.closest<HTMLElement>(q)).find(Boolean)
  const col = near('[data-drop]'); if (col) { const r = col.getBoundingClientRect(); return { date: col.dataset.drop!, min: Math.max(0, Math.min(1440 - SNAP, snap(((y - r.top) / HOUR) * 60))) } }
  const day = near('[data-date]')?.dataset.date; return day ? { date: day } : null
}
const due = (t: Task) => (t.due ? `${t.overdue ? 'Overdue, ' : 'Due '}${shortDate(t.due)}` : 'No date')

/** My open tasks beside the calendar. A task is dragged onto a time, or planned with its button. */
export function TaskList({ tz, canPlan, into, onHover, onPlan, className }: { tz: string; canPlan: boolean; /** The page the calendar is on, which may stand beside another one. */ into: HTMLElement | null; onHover?: (d: Drop | null) => void; onPlan: (t: Task, d: Drop | null) => void; className?: string }) {
  const q = useTasks(), [text, setText] = useState(''), [lift, setLift] = useState<{ t: Task; x: number; y: number; at: Drop | null } | null>(null)
  const all = q.data?.data ?? [], fits = all.filter((t) => `${t.name} ${t.key} ${t.board_name}`.toLowerCase().includes(text.trim().toLowerCase())), parts = [['Not planned yet', fits.filter((t) => !t.planned_date)], ['Planned', fits.filter((t) => t.planned_date)]] as const
  const grab = (e: RPointer, t: Task) => {
    if (!into || e.button !== 0 || e.pointerType === 'touch' || (!canPlan && !t.can_set_due) || (e.target as HTMLElement).closest('button')) return; e.preventDefault(); const x = e.clientX, y = e.clientY; let at: Drop | null = null, on = false
    const step = (m: PointerEvent) => { if (!on && Math.hypot(m.clientX - x, m.clientY - y) < 5) return; on = true; at = under(m.clientX, m.clientY, into); setLift({ t, x: m.clientX, y: m.clientY, at }); onHover?.(at) }
    const end = () => { removeEventListener('pointermove', step); removeEventListener('pointerup', up); removeEventListener('pointercancel', end); removeEventListener('keydown', esc, true); setLift(null); onHover?.(null) }
    const up = () => { end(); if (on) { const quiet = (c: MouseEvent) => { c.preventDefault(); c.stopPropagation() }; addEventListener('click', quiet, { capture: true, once: true }); setTimeout(() => removeEventListener('click', quiet, true), 0); if (at) onPlan(t, at) } }, esc = (k: KeyboardEvent) => { if (k.key === 'Escape') { k.stopPropagation(); end() } }
    addEventListener('pointermove', step); addEventListener('pointerup', up); addEventListener('pointercancel', end); addEventListener('keydown', esc, true)
  }
  return <div className={cn('flex min-h-0 flex-col', className)}><SearchInput data-action="calendar.task-list.search" className="mb-2 w-full" placeholder="Search my open tasks" value={text} onChange={setText} />
    <div className="min-h-0 flex-1 overflow-y-auto">{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Rows n={5} /> : !fits.length ? <Empty title={all.length ? 'Nothing matches' : 'No open tasks'} body={all.length ? undefined : 'Tasks you are on appear here.'} /> : parts.map(([title, list]) => list.length > 0 && <section key={title} className="mb-3"><h3 className="mb-1.5 flex gap-1.5 text-xs font-medium text-ink-2">{title}<span className="text-ink-3">{list.length}</span></h3>
      <ul className="grid grid-cols-[minmax(0,1fr)] gap-1.5">{list.map((t) => <li key={t.id} data-item={t.id} onPointerDown={(e) => grab(e, t)} className={cn('group flex items-start gap-1.5 rounded-md border border-line bg-surface p-2', into && (canPlan || t.can_set_due) && 'cursor-grab select-none', lift?.t.id === t.id && 'opacity-50')}>{into && <GripVertical aria-hidden className="mt-0.5 size-3.5 shrink-0 text-ink-3" />}
        <div className="min-w-0 flex-1"><Link data-action="calendar.task-list.open" draggable={false} href={t.url} className="line-clamp-2 text-sm font-medium break-words hover:underline">{t.name}</Link><p className="truncate text-xs text-ink-3"><span className={cn(t.overdue && 'font-medium text-danger')}>{due(t)}</span> · {t.board_name}</p>{t.planned_date && <p className="text-xs text-ink-2">Planned {shortDate(t.planned_date)}{t.planned_start ? `, ${time(t.planned_start, tz)}` : ''} · {hm(t.planned_minutes)}</p>}</div>
        {(canPlan || t.can_set_due) && <Button data-action="calendar.task-list.plan" className="h-7 shrink-0 px-2 text-xs" icon={CalendarPlus} aria-label={`Plan ${t.name}`} onClick={() => onPlan(t, null)}>Plan</Button>}</li>)}</ul></section>)}</div>
    {lift && createPortal(<div aria-hidden className="pointer-events-none fixed z-50 max-w-64 truncate rounded-md border border-line bg-raised px-3 py-1.5 text-sm font-medium shadow-2" style={{ top: lift.y + 12, ...(lift.x > innerWidth - 280 ? { right: innerWidth - lift.x + 12 } : { left: lift.x + 12 }) }}>{lift.t.name}<span className="ml-2 text-xs font-normal text-ink-2">{lift.at ? `${shortDate(lift.at.date)}${lift.at.min === undefined ? '' : `, ${hhmm(lift.at.min)}`}` : 'Drop it on a time'}</span></div>, document.body)}</div>
}

/** What a time means for a task: work I plan to do then, or the day it is due. */
export function PlanTask({ task, at, tz, canPlan, onClose }: { task: Task; at: { date: string; min: number }; tz: string; canPlan: boolean; onClose: () => void }) {
  const [date, setDate] = useState(at.date), [from, setFrom] = useState(hhmm(at.min)), [long, setLong] = useState('1:00'); useEffect(() => { setDate(at.date); setFrom(hhmm(at.min)) }, [at.date, at.min])
  const minutes = parseDuration(long) ?? 0, start = minutesOf(from), end = relative(start + minutes, date); const plan = useAction(() => api.post(`/time/tasks/${task.id}/plan`, { start: instant({ date, min: start }, tz).toISOString(), end: instant(end, tz).toISOString() }), TOUCHED), move = useAction(() => api.put(`/time/tasks/${task.id}/due`, { date }), [...TOUCHED, 'my-work', 'board', 'items'])
  const go = () => { if (canPlan && date && minutes > 0 && !plan.isPending) plan.mutate(undefined, { onSuccess: onClose }) }
  return <Dialog data-action="calendar.plan-task" open onOpenChange={onClose} title={task.name} description={`${due(task)} · ${task.board_name}`} footer={<><Button data-action="calendar.plan-task.cancel" variant="ghost" className="mr-auto" onClick={onClose}>Cancel</Button>{task.can_set_due && <Button data-action="calendar.plan-task.due-date" disabled={!date} loading={move.isPending} onClick={() => move.mutate(undefined, { onSuccess: onClose })}>Due date</Button>}{canPlan && <Button data-action="calendar.plan-task.plan-time" variant="primary" disabled={!date || minutes <= 0} loading={plan.isPending} onClick={go}>Plan time</Button>}</>}>
    <form className="grid gap-3 sm:grid-cols-3" onSubmit={(e) => { e.preventDefault(); go() }}><FormField label="Day">{(p) => <Input data-action="calendar.plan-task.date" {...p} type="date" value={date} onChange={(e) => setDate(e.target.value)} />}</FormField>
      {canPlan && <><FormField label="From" hint={zoneName(tz)}>{(p) => <Input data-action="calendar.plan-task.from" {...p} type="time" step={900} value={from} onChange={(e) => e.target.value && setFrom(e.target.value)} />}</FormField><FormField label="How long" hint={minutes > 0 ? `Until ${hhmm(end.min)}${end.date !== date ? ', the next day' : ''}` : undefined} error={minutes > 0 ? undefined : 'Such as 1:30 or 45m'}>{(p) => <Input data-action="calendar.plan-task.long" {...p} value={long} onChange={(e) => setLong(e.target.value)} />}</FormField></>}<button data-action="calendar.plan-task.submit" type="submit" className="hidden" /></form>
    <p className="mt-3 text-sm text-ink-2">{canPlan && <><b className="font-medium">Plan time</b> puts it in your calendar; it isn’t logged until you confirm it. </>}{task.can_set_due && <><b className="font-medium">Due date</b> changes the day the task is due for everybody.</>}</p></Dialog>
}
