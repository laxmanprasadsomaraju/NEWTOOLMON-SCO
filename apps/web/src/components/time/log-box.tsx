'use client'
import { Check, Plus, Trash2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError, type Row } from '@/lib/api'
import { hhmm, instant, minutesOf, spot } from '@/lib/calendar'
import { useAction, useCan, useList } from '@/lib/data'
import { cn, date, hm, parseDuration } from '@/lib/format'
import { lacking, rounded, type Cell, type GridRow } from '@/lib/timesheet'
import { Button, Checkbox, IconButton, Input, Pill, PopoverAt, Skeleton, Textarea } from '@/components/ui'
import { RefPicker } from '@/components/records'
import { AFFECTED, useDefaults, useZone } from './use-week'

const QUICK = [15, 30, 60, 120, 240]
const NEEDS = { note: 'a note', work_type: 'a type of work', project: 'a project', item: 'a task', times: 'a start and an end' }
type Form = { t: string; note: string; type?: { id: string; name?: string } | null; billable?: boolean; from: string; to: string }
const fixed = (e: Row) => e.running || ['approved', 'invoiced'].includes(e.status) || !!e.document_line_id

export type Spot = { at: HTMLElement; row: GridRow; day: string; /** Typed into the cell already. */ minutes?: number }
/** Everything about one cell of the timesheet in one small box: how long, what for, billable or not, and whether the task is finished. */
export function LogBox({ spot: s, user, name, left, onClose, onNext }: { spot: Spot; user: string; name: string; /** Minutes the day still has. */ left: number; onClose: () => void; onNext: () => void }) {
  return <PopoverAt at={s.at} onClose={onClose} label={`${name}, ${date(s.day, 'EEEE d MMMM')}`}><Box key={`${s.day}${name}`} spot={s} cell={s.row.days[s.day]} user={user} name={name} left={left} onClose={onClose} onNext={onNext} /></PopoverAt>
}
function Box({ spot: { row, day, minutes }, cell, user, name, left, onClose, onNext }: { spot: Spot; cell?: Cell; user: string; name: string; left: number; onClose: () => void; onNext: () => void }) {
  const ids = cell?.entry_ids ?? [], list = useList('time_entries', { filter: { field: 'id', op: 'in', value: ids }, sort: 'started_at,created_at', limit: 100 }, ids.length > 0), entries = ids.length ? list.data?.data : []; const tz = useZone(), may = useCan()
  // One entry opens ready to change. With several, or time typed on top of what is there, a new one is added.
  const only = entries?.length === 1 && minutes === undefined && !fixed(entries[0]!) ? entries[0]! : null; const [picked, setPicked] = useState<Row | 'new' | null>(null), edit = picked === 'new' ? null : (picked ?? only)
  const blank = (e: Row | null): Form => ({ t: e ? hm(e.minutes) : minutes ? hm(minutes) : '', note: e?.note ?? '', ...(e && { type: e.work_type_id ? { id: e.work_type_id, name: e._labels?.work_type_id } : null, billable: !!e.billable }), from: e?.started_at ? hhmm(spot(e.started_at, tz).min) : '', to: e?.ended_at ? hhmm(spot(e.ended_at, tz).min) : '' })
  const [v, setV] = useState<Form>(() => blank(null)), [told, setTold] = useState(false), [finish, setFinish] = useState(false), [touched, setTouched] = useState({ type: false, billable: false }); const set = (p: Partial<Form>) => setV((x) => ({ ...x, ...p })); const time = useRef<HTMLInputElement>(null)
  const editId = edit?.id; useEffect(() => { if (edit) setV(blank(edit)); setTouched({ type: false, billable: false }); setTold(false); requestAnimationFrame(() => { time.current?.focus(); time.current?.select() }) }, [editId]) // eslint-disable-line react-hooks/exhaustive-deps
  const offered = !ids.length && !row.work_type; const chosen = touched.type || edit ? v.type : offered ? undefined : row.work_type
  const d = useDefaults({ user, item: row.item?.id, project: row.project?.id, type: chosen === undefined ? undefined : (chosen?.id ?? 'none') }).data; const type = chosen === undefined ? d?.work_type : chosen
  // The server's answer counts until somebody says otherwise; an entry keeps what it has until its type changes.
  const billable = touched.billable ? !!v.billable : edit && !touched.type ? !!edit.billable : (d?.billable ?? true), own = d && billable !== d.billable
  const p = d?.policy, timed = p?.require.includes('times') || !!edit?.started_at, span = v.from && v.to ? (minutesOf(v.to) - minutesOf(v.from) + 1440) % 1440 : 0; const typed = timed && span ? span : parseDuration(v.t), n = typed ?? 0, will = p ? rounded(p, n) : n; const wrong = typed === null || n > 1440
  const others = (cell?.minutes ?? 0) - (edit?.minutes ?? 0), miss = p ? lacking(p, { note: v.note.trim(), work_type: type, project: row.project, item: row.item, times: v.from && v.to }) : []
  const save = useAction(async () => {
    const at = (t: string, after?: string) => instant({ date: day, min: minutesOf(t) + (after && minutesOf(t) <= minutesOf(after) ? 1440 : 0) }, tz).toISOString()
    const was = blank(edit), moved = v.from !== was.from || v.to !== was.to
    const b = { ...(timed && v.from && v.to ? !moved ? {} : { started_at: at(v.from), ended_at: at(v.to, v.from) } : { minutes: n }), note: v.note.trim() || null }
    if (edit) await api.patch(`/r/time_entries/${edit.id}`, { ...b, ...(touched.type && { work_type_id: type?.id ?? null }), ...(billable !== !!edit.billable && { billable }) })
    else await api.post('/r/time_entries', { user_id: user, date: day, ...b, ...(row.item && { item_id: row.item.id }), ...(row.project && { project_id: row.project.id }), ...(type && { work_type_id: type.id }), ...(touched.billable && { billable }) })
    if (finish && row.item) await api.post(`/time/tasks/${row.item.id}/done`).catch((e) => { toast.error(`The time is saved, but the task isn’t marked as done: ${(e as Error).message}`) })
  }, [...AFFECTED, 'boards', 'items', 'my-work'], true)
  const drop = useAction((id: string) => api.del(`/r/time_entries/${id}`), AFFECTED); const err = save.error instanceof ApiError ? save.error.message : save.error ? 'This didn’t save. Try again.' : null
  const go = (next: boolean) => { if (save.isPending) return; if (wrong || !n || miss.length) { setTold(true); if (miss[0] === 'note' && n) document.getElementById('log-note')?.focus(); else time.current?.focus(); return } save.mutate(undefined, { onSuccess: next ? onNext : onClose }) }
  if (!entries) return <Skeleton className="h-40" />
  return <form className="grid gap-3 text-sm" onSubmit={(e) => { e.preventDefault(); go(false) }} onKeyDown={(e) => { if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); go(true) } }}>
    <div className="min-w-0"><p className="truncate font-medium">{name}</p><p className="truncate text-xs text-ink-3">{[date(day, 'EEEE d MMMM'), row.item && row.project?.name, row.client?.name].filter(Boolean).join(' · ')}</p></div>
    {(entries.length > 1 || (entries.length > 0 && !only)) && <ul className="-mx-1 grid max-h-36 overflow-y-auto">{entries.map((e) => <li key={e.id} data-item={e.id}><button type="button" data-action="time.log-box.entry" data-item={e.id} disabled={fixed(e)} aria-pressed={edit?.id === e.id} onClick={() => setPicked(e)} className={cn('flex min-h-8 w-full items-center gap-2 rounded-md px-1.5 py-1 text-left hover:bg-hover', edit?.id === e.id && 'bg-accent-soft')}><span className="w-11 font-medium">{hm(e.minutes)}</span><span className="min-w-0 flex-1 truncate text-ink-2">{e.note || e._labels?.work_type_id || 'No note'}</span>{!e.billable && <Pill>Not billable</Pill>}</button></li>)}</ul>}
    {edit && <Button data-action="time.log-box.add-another" variant="ghost" icon={Plus} className="-my-1 justify-self-start" onClick={() => { setPicked('new'); setV(blank(null)) }}>Add another entry</Button>}
    {timed && <div className="grid grid-cols-2 gap-2"><Input type="time" data-action="time.log-box.from" aria-label="From" value={v.from} onChange={(e) => set({ from: e.target.value })} /><Input type="time" data-action="time.log-box.to" aria-label="To" value={v.to} onChange={(e) => set({ to: e.target.value })} /></div>}
    <div><div className="flex gap-2"><Input ref={time} autoFocus data-action="time.log-box.time" aria-label="Time" aria-describedby="log-time-hint" aria-invalid={wrong || (told && !n) || undefined} placeholder="1:30" autoComplete="off" className="w-20 text-center text-base font-medium" readOnly={!!(timed && span)} value={timed && span ? hm(span) : v.t} onFocus={(e) => e.target.select()} onChange={(e) => set({ t: e.target.value })} /><div className="flex flex-1 flex-wrap gap-1" role="group" aria-label="Quick lengths">{[...QUICK.filter((m) => !left || m < left), ...(left > 0 ? [left] : [])].map((m) => <button key={m} data-item={m} type="button" data-action="time.log-box.quick" data-value={m} disabled={!!(timed && span)} aria-pressed={n === m} onClick={() => { set({ t: hm(m) }); time.current?.focus() }} title={m === left ? 'What this day still has' : undefined} className={cn('h-8.5 rounded-md border px-2 text-xs', n === m ? 'border-accent bg-accent-soft text-accent-ink' : 'border-line text-ink-2 hover:bg-hover')}>{m === left ? `Rest ${hm(m)}` : hm(m)}</button>)}</div></div>
      <p id="log-time-hint" className={cn('mt-1 text-xs', wrong || (told && !n) ? 'text-danger' : 'text-ink-3')}>{wrong ? 'Try 1:30, 1.5 or 1h30m, up to 24 hours' : told && !n ? 'How long did it take?' : n > 0 && will !== n ? `Saved as ${hm(will)}: time here is rounded to ${p!.round_to} minutes${p!.min_minutes > 0 ? `, ${hm(p!.min_minutes)} at least` : ''}` : p?.max_day_minutes ? `At most ${hm(p.max_day_minutes)} a day` : '1:30, 1.5 or 1h30m'}</p></div>
    <Textarea id="log-note" data-action="time.log-box.note" aria-label="What did you do?" rows={2} placeholder={`What did you do?${p?.require.includes('note') ? ' Needed here.' : ''}`} aria-invalid={(told && miss.includes('note')) || undefined} value={v.note} onChange={(e) => set({ note: e.target.value })} />
    <RefPicker data-action="time.log-box.type" resource="work_types" aria-label="Type of work" placeholder={p?.require.includes('work_type') ? 'Type of work, needed here' : 'Type of work'} aria-invalid={told && miss.includes('work_type')} value={type?.id} label={type?.name} onChange={(id, r) => { setTouched((x) => ({ ...x, type: true })); set({ type: id ? { id, name: r?.name as string } : null }) }} />
    <div className="grid gap-2"><label className="flex items-start gap-2"><Checkbox data-action="time.log-box.billable" className="mt-0.5" checked={billable} onChange={(x) => { setTouched((y) => ({ ...y, billable: true })); set({ billable: x }) }} label="Billable" /><span>Billable<span className="block text-xs text-ink-3">{!d ? ' ' : own ? 'Set by hand' : d.billable_why}</span></span></label>
      {row.item && d?.can_finish && <label className="flex items-center gap-2"><Checkbox data-action="time.log-box.done" checked={finish} onChange={setFinish} label="Mark task as done" />Mark task as done</label>}</div>
    {(err || (told && miss.length > 0)) && <p role="alert" className="rounded-md bg-danger-soft px-2.5 py-1.5 text-danger">{err ?? `Time here needs ${miss.map((m) => NEEDS[m]).join(' and ')}.`}</p>}
    {others > 0 && n > 0 && <p className="text-xs text-ink-3">{hm(others + will)} on this day with the other {entries.length - (edit ? 1 : 0) === 1 ? 'entry' : 'entries'}</p>}
    <div className="flex items-center gap-2">{edit && may('time', 'delete') && <IconButton data-action="time.log-box.remove" label="Remove this entry" icon={Trash2} type="button" disabled={drop.isPending} onClick={() => drop.mutate(edit.id, { onSuccess: () => { if (entries.length > 1) setPicked('new'); else onClose() } })} />}<Button data-action="time.log-box.save-and-next" type="button" className="ml-auto" title="Ctrl+Enter" onClick={() => go(true)}>Save and next</Button><Button data-action="time.log-box.save" type="submit" variant="primary" icon={Check} loading={save.isPending}>Save</Button></div>
  </form>
}
