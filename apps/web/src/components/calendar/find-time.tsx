'use client'
import { useQuery } from '@tanstack/react-query'
import { Check } from 'lucide-react'
import { useState } from 'react'
import { api, qs } from '@/lib/api'
import { spot, time, zoneName } from '@/lib/calendar'
import { useMe, useMembers } from '@/lib/data'
import { cn, date } from '@/lib/format'
import { shift } from '@/lib/planner'
import { Avatar, Button, Dialog, Empty, ErrorState, FormField, SearchInput, Select } from '@/components/ui'
import { Rows } from '@/components/business'
import type { NewSpan } from './time-grid'

type Free = { timezone: string; slots: { start: string; end: string }[]; more: boolean }
const LONG = [15, 30, 45, 60, 90, 120].map((m) => ({ value: String(m), label: m < 60 ? `${m} minutes` : m === 60 ? '1 hour' : `${m / 60} hours` }))
/** Times that suit everybody. Choosing one opens the meeting with the people already in it. */
export function FindTime({ today, onClose, onPick }: { today: string; onClose: () => void; onPick: (s: NewSpan) => void }) {
  const me = useMe().data!.user.id, all = (useMembers().data ?? []).filter((m) => m.active && m.role !== 'guest' && m.user_id !== me); const [who, setWho] = useState<string[]>([]), [text, setText] = useState(''), [minutes, setMinutes] = useState('30'), [from, setFrom] = useState(today); const to = shift(from, 13)
  const q = useQuery({ queryKey: ['calendar', 'free', who, minutes, from], enabled: who.length > 0, queryFn: () => api.get<Free>(`/calendar/free${qs({ user_ids: who.join(','), minutes, from, to })}`) })
  const days = new Map<string, Free['slots']>(); for (const s of q.data?.slots ?? []) { const d = spot(s.start, q.data!.timezone).date; days.set(d, [...(days.get(d) ?? []), s]) }
  const list = all.filter((m) => m.name.toLowerCase().includes(text.trim().toLowerCase()))
  return <Dialog data-action="calendar.find-time" size="lg" open onOpenChange={onClose} title="Find a time" description="Within everybody’s working hours, away from holidays, days off and what is in their calendars. You see when they are free, not what they do.">
    <div className="grid gap-5 md:grid-cols-[230px_minmax(0,1fr)]"><div className="grid content-start gap-3"><FormField label="How long">{(p) => <Select data-action="calendar.find-time.minutes" {...p} value={minutes} onChange={(v) => setMinutes(v ?? '30')} options={LONG} />}</FormField>
      <div><p className="mb-1.5 text-sm font-medium">With whom</p>{all.length > 8 && <SearchInput data-action="calendar.find-time.search" className="mb-1.5 w-full" placeholder="Search people" value={text} onChange={setText} />}<ul className="grid max-h-60 gap-px overflow-y-auto">{list.map((m) => { const on = who.includes(m.user_id); return <li key={m.user_id} data-item={m.user_id}><button type="button" data-action="calendar.find-time.person" role="checkbox" aria-checked={on} onClick={() => setWho(on ? who.filter((x) => x !== m.user_id) : [...who, m.user_id].slice(0, 19))} className={cn('flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-hover', on && 'bg-active font-medium')}><Avatar name={m.name} src={m.avatar_url} color={m.color ?? undefined} size={22} /><span className="min-w-0 flex-1 truncate">{m.name}</span>{on && <Check aria-hidden className="size-4 shrink-0" />}</button></li> })}</ul></div></div>
      <div className="min-w-0"><div className="mb-2 flex items-center gap-2"><p className="flex-1 text-sm font-medium">{date(from, 'd MMM')} – {date(to, 'd MMM yyyy')}</p><Button data-action="calendar.find-time.earlier" size="sm" disabled={from <= today} onClick={() => setFrom(shift(from, -14) < today ? today : shift(from, -14))}>Earlier</Button><Button data-action="calendar.find-time.later" size="sm" onClick={() => setFrom(shift(from, 14))}>Later</Button></div>
        {!who.length ? <Empty title="Choose who should be there" body="You are always counted in." /> : q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Rows n={5} /> : !days.size ? <Empty title="No time suits everybody" body="Try a shorter meeting, fewer people, or later days." /> : <div className="grid max-h-[50vh] content-start gap-4 overflow-y-auto" role="group" aria-label="Free times">{[...days].map(([d, l]) => <section key={d}><h3 className="mb-1.5 text-xs font-medium text-ink-2">{date(d, 'EEEE d MMMM')}</h3><div className="grid grid-cols-[repeat(auto-fill,minmax(84px,1fr))] gap-1.5">{l.map((s) => <button key={s.start} data-item={s.start} type="button" data-action="calendar.find-time.slot" data-value={s.start} onClick={() => onPick({ user: me, start: new Date(s.start), end: new Date(s.end), who })} className="h-9 rounded-md border border-line text-sm tabular-nums hover:border-accent hover:bg-hover">{time(s.start, q.data!.timezone)}</button>)}</div></section>)}<p className="text-xs text-ink-3">Times are {q.data.timezone.replace(/_/g, ' ')}, {zoneName(q.data.timezone)}.{q.data.more ? ' There are more on later days.' : ''}</p></div>}</div></div></Dialog>
}
