'use client'
import { CoverMark } from '@/components/cover/mark'
import { useQuery } from '@tanstack/react-query'
import { Play, Plus, Square } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useState } from 'react'
import { api, type Row } from '@/lib/api'
import { useAction, useCan, useList, useMe } from '@/lib/data'
import { cn, date, hm, human, iso, shortDate } from '@/lib/format'
import { weekOf } from '@/lib/timesheet'
import { Button, IconButton, Input } from '@/components/ui'
import { Finish, useFinish, type Stated } from '@/components/boards/finish'
import { NewTask } from '@/components/boards/new-task'
import { RefPicker } from '@/components/records'
import { useMyWeek } from '@/components/time/my-week-page'
import { RowLink, Rows, Section } from './section'

type Buckets = Record<'overdue' | 'today' | 'this_week' | 'next_week' | 'later' | 'no_date', Row[]>
export const useMyWork = () => useQuery({ queryKey: ['my-work'], queryFn: () => api.get<{ buckets: Buckets }>('/my-work'), select: (d) => d.buckets })
const dueOf = (r: Row): string | undefined => r.due ?? r.due_date ?? r.date ?? undefined
function Work({ row, late, fin }: { row: Row; late?: boolean; fin: ReturnType<typeof useFinish> }) {
  const done = fin.done.has(row.id)
  const where = boardName(row); return <li data-item={row.id} className={cn('flex items-center pl-1.5', done && 'opacity-50')}><Finish w={row as Row & Stated} done={done} set={fin.set} /><div className="min-w-0 flex-1"><RowLink href={`/items/${row.id}`}><span className={cn('min-w-0 flex-1 truncate font-medium', done && 'line-through')}>{row.name}</span><CoverMark item={row.id} plain />{where && <span className="hidden max-w-40 truncate text-xs text-ink-3 sm:inline">{where}</span>}{dueOf(row) && <span className={cn('shrink-0 text-xs', late ? 'font-medium text-danger' : 'text-ink-2')}>{late ? `Due ${shortDate(dueOf(row))}` : shortDate(dueOf(row))}</span>}</RowLink></div></li>
}
const boardName = (r: Row): string | undefined => r.board_name ?? r._labels?.board_id
export function Today() {
  const q = useMyWork(), fin = useFinish(), can = useCan(), [adding, setAdding] = useState(false), late = q.data?.overdue ?? [], now = q.data?.today ?? [], rows = [...late.map((r) => ({ r, late: true })), ...now.map((r) => ({ r, late: false }))]
  return <Section title="Today" href="/my-work" more="My work" end={<>{late.length > 0 && <span className="text-xs text-danger">{late.length} overdue</span>}{can('work', true) && <IconButton data-action="home.work.add-task" label="Add task" icon={Plus} onClick={() => setAdding(true)} />}</>}><Rows q={{ ...q, data: q.data && rows.slice(0, 12) }} empty="Nothing due today. Work assigned to you with today's date shows up here." count={5}>{({ r, late }) => <Work key={r.id} row={r} late={late} fin={fin} />}</Rows>{adding && <NewTask open path="/home" onClose={() => setAdding(false)} />}</Section>
}
export function Upcoming() { const q = useMyWork(), fin = useFinish(); return <Section title="Coming up" href="/my-work" more="My work"><Rows q={{ ...q, data: q.data && [...(q.data.this_week ?? []), ...(q.data.next_week ?? [])].slice(0, 8) }} empty="Nothing dated in the next two weeks.">{(r) => <Work key={r.id} row={r} fin={fin} />}</Rows></Section> }

/** The week in seven columns: what is logged of what is expected, and where something is missing. */
export function WeekCard() {
  const start = useMe().data?.org.week_start; const q = useMyWeek(weekOf(iso(new Date()), start)), w = q.data; const n = w?.missing_days.length ?? 0; const status = w?.timesheet?.status as string | undefined
  return <Section title="My week" href="/my-week" more="Open" end={w && <span className={cn('text-xs', n ? 'text-warn' : 'text-ink-3')}>{n ? `${n === 1 ? 'One day' : `${n} days`} missing` : status && status !== 'open' ? human(status) : `${hm(w.minutes)} of ${hm(w.expected_minutes)}`}</span>}><Rows q={{ data: w ? [w] : undefined, error: q.error, isPending: q.isPending, refetch: q.refetch }} empty="" count={2}>{(w) => <li key={w.start} data-item={w.start}><Link data-action="home.work.my-week" href="/my-week" className="grid grid-cols-7 gap-px bg-line hover:opacity-90">{w.days.map((d) => <span key={d.date} className={cn('grid gap-0.5 bg-surface px-1 py-2 text-center text-xs', d.date === w.today && 'bg-accent-soft')}><span className="text-ink-3">{date(d.date, 'EEE')}</span><span className={cn('font-medium', d.missing_minutes > 0 && 'text-warn')}>{d.minutes || d.expected_minutes ? hm(d.minutes) : '–'}</span></span>)}</Link>{w.suggested.count > 0 && <Link data-action="home.work.suggestions" href="/my-week" className="block border-t border-line px-3 py-2 text-sm hover:bg-hover">{w.suggested.count === 1 ? 'One suggestion' : `${w.suggested.count} suggestions`} to log, {hm(w.suggested.minutes)}</Link>}</li>}</Rows></Section>
}
export function TimerCard() {
  const me = useMe().data, today = iso(new Date()); const cur = useQuery({ queryKey: ['time_entries', 'current'], queryFn: () => api.get<Row | null>('/time/current') }); const run = cur.data?.id ? cur.data : null
  const list = useList('time_entries', { filter: { and: [{ field: 'date', op: 'eq', value: today }, { field: 'user_id', op: 'eq', value: me?.user.id }] }, limit: 200 }, !!me)
  const [note, setNote] = useState(''), [project, setProject] = useState<string | null>(null), [, tick] = useState(0); useEffect(() => { if (!run) return; const t = setInterval(() => tick((n) => n + 1), 1000); return () => clearInterval(t) }, [run])
  const start = useAction(() => api.post('/time/start', { note: note.trim() || undefined, project_id: project ?? undefined }), ['time_entries']), stop = useAction(() => api.post('/time/stop'), ['time_entries', 'projects'])
  const secs = run ? Math.max(0, (Date.now() - Date.parse(run.started_at)) / 1000) : 0; const done = (list.data?.data ?? []).filter((e) => !e.running).reduce((s, e) => s + Number(e.minutes ?? 0), 0)
  return <Section title="Time today" href="/time" more="Timesheet" end={<span className="font-mono text-xs text-ink-2">{hm(done + secs / 60)}</span>}><div className="card p-3">
    {run ? <div className="flex items-center gap-3"><div className="min-w-0 flex-1"><p className="truncate text-sm font-medium">{run._labels?.item_id ?? run._labels?.project_id ?? run.note ?? 'Untitled work'}</p><p className="font-mono text-xl" role="timer">{hm(secs / 60)}<span className="text-ink-3">:{String(Math.floor(secs % 60)).padStart(2, '0')}</span></p></div><Button data-action="home.work.stop" icon={Square} loading={stop.isPending} onClick={() => stop.mutate(undefined)}>Stop</Button></div>
      : <form className="grid gap-2" onSubmit={(e) => { e.preventDefault(); start.mutate(undefined, { onSuccess: () => setNote('') }) }}><Input data-action="home.work.what-are-you-working-on" aria-label="What are you working on?" placeholder="What are you working on?" value={note} onChange={(e) => setNote(e.target.value)} /><div className="flex gap-2"><RefPicker data-action="home.work.project" aria-label="Project" resource="projects" value={project} onChange={setProject} placeholder="No project" className="min-w-0 flex-1" /><Button data-action="home.work.start-timer" type="submit" icon={Play} size="md" loading={start.isPending}>Start timer</Button></div></form>}
  </div></Section>
}
