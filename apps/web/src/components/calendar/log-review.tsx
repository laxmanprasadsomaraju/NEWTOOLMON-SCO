'use client'
import { CalendarCheck, Wand2 } from 'lucide-react'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { time, type Suggestion } from '@/lib/calendar'
import { useAction } from '@/lib/data'
import { cn, date, hm, parseDuration } from '@/lib/format'
import { Button, Checkbox, Dialog, Empty, ErrorState, IconButton, Input } from '@/components/ui'
import { RefPicker } from '@/components/records'
import { Rows } from '@/components/business'
import { useLog, useSkip, useSuggestions } from './use-calendar'

const WORD: Record<string, string> = { activity: 'Meeting', meeting: 'Meeting', event: 'Calendar', booking: 'Booked', planned: 'Planned' }
type Edit = { off?: boolean; project?: { id: string | null; name?: string }; t?: string }
/** A day or a week of suggestions, checked over before they become entries. */
export function LogReview({ from, to, tz, open, onClose }: { from: string; to: string; tz: string; open: boolean; onClose: () => void }) {
  const q = useSuggestions(from, to, open), log = useLog(), skip = useSkip(); const [edit, setEdit] = useState<Record<string, Edit>>({}); useEffect(() => { if (open) setEdit({}) }, [open, from, to])
  const rule = useAction((s: { s: Suggestion; p: { id: string | null; name?: string } }) => api.post('/time/rules', { name: s.s.title, match: { words: [s.s.title] }, project_id: s.p.id }), ['suggestions', 'calendar', 'time_rules'])
  const list = (q.data ?? []).map((s) => { const e = edit[s.origin] ?? {}; const project = e.project ?? { id: s.project_id ?? null, name: s.project_name ?? undefined }; const t = e.t ?? hm(s.minutes), n = parseDuration(t); return { s, project, t, n, changed: !!e.project && e.project.id !== s.project_id, on: e.off === undefined ? !!(project.id || s.item_id) : !e.off } }); const on = list.filter((x) => x.on && x.n); const sum = on.reduce((a, x) => a + x.n!, 0); const set = (o: string, p: Edit) => setEdit((x) => ({ ...x, [o]: { ...x[o], ...p } }))
  const days = [...new Set(list.map((x) => x.s.date))]
  return <Dialog data-action="calendar.log-review" size="lg" open={open} onOpenChange={onClose} title={from === to ? 'Log this day' : 'Log these days'} description="Suggested from your meetings, calendars, bookings and plans. Nothing counts until you log it." footer={list.length ? <><span className="mr-auto self-center text-sm text-ink-2">{on.length} chosen, {hm(sum)}</span><Button data-action="calendar.log-review.cancel" onClick={onClose}>Cancel</Button><Button data-action="calendar.log-review.log" variant="primary" disabled={!on.length} loading={log.isPending} onClick={() => log.mutate({ entries: on.map((x) => ({ origin: x.s.origin, project_id: x.project.id, ...(x.n !== x.s.minutes && { minutes: x.n }) })) }, { onSuccess: (r) => { toast(`${r.logged.length} ${r.logged.length === 1 ? 'entry' : 'entries'} logged${r.skipped.length ? `, ${r.skipped.length} left out` : ''}`); onClose() } })}>Log {hm(sum)}</Button></> : undefined}>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Rows n={4} /> : !list.length ? <Empty icon={CalendarCheck} title="Nothing left to log" body="Everything that happened in these days is on your timesheet." /> : days.map((d) => <section key={d} className="mb-4"><h3 className="mb-1.5 text-sm text-ink-2">{date(d, 'EEEE d MMMM')}</h3><ul className="divide-y divide-line rounded-lg border border-line">{list.filter((x) => x.s.date === d).map((x) => <li key={x.s.origin} data-item={x.s.origin} className={cn('grid grid-cols-[auto_1fr_auto] items-center gap-x-3 gap-y-2 px-3 py-2.5 sm:grid-cols-[auto_minmax(0,1fr)_200px_72px_auto]', !x.on && 'text-ink-3')}>
      <Checkbox data-action="calendar.log-review.choose" checked={x.on} onChange={(v) => set(x.s.origin, { off: !v })} label={x.s.title} /><div className="min-w-0"><p className="truncate text-sm font-medium">{x.s.title}</p><p className="truncate text-xs text-ink-3">{[x.s.start ? `${time(x.s.start, tz)}${x.s.end ? ` – ${time(x.s.end, tz)}` : ''}` : WORD[x.s.kind], x.s.item_name, x.s.why].filter(Boolean).join(' · ')}</p></div>
      <Button data-action="calendar.log-review.skip" variant="ghost" className="text-xs sm:order-last" onClick={() => skip.mutate({ origins: [x.s.origin] })}>Not work</Button>
      <span className="col-span-2 col-start-1 flex min-w-0 items-center gap-1 sm:col-span-1 sm:col-start-auto"><RefPicker data-action="calendar.log-review.project" aria-label={`Project for ${x.s.title}`} placeholder="Choose a project" resource="projects" value={x.project.id} label={x.project.name} onChange={(id, r) => set(x.s.origin, { project: { id, name: r?.name }, off: !id })} />{x.changed && x.project.id && <IconButton data-action="calendar.log-review.always" label="Always suggest this project for this title" icon={Wand2} loading={rule.isPending} onClick={() => rule.mutate({ s: x.s, p: x.project }, { onSuccess: () => toast(`From now on “${x.s.title}” is suggested for ${x.project.name}`) })} />}</span>
      <Input data-action="calendar.log-review.time" aria-label={`Time for ${x.s.title}`} className="w-18 text-right" value={x.t} aria-invalid={!x.n || undefined} onChange={(e) => set(x.s.origin, { t: e.target.value })} /></li>)}</ul></section>)}</Dialog>
}
