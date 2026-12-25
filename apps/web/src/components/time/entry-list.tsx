'use client'
import { Pencil, Play, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { api, type Filter, type Row } from '@/lib/api'
import { useAction, useCan, useList, useMe } from '@/lib/data'
import { cn, hm } from '@/lib/format'
import { Confirm, Empty, ErrorState, IconButton, Pill } from '@/components/ui'
import { Rows } from '@/components/business'
import { EntryDialog } from './entry-dialog'
import { AFFECTED } from './use-week'

const clock = (s?: string | null) => (s ? new Date(s).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' }) : '')
export function EntryList({ filter, canEdit, empty }: { filter: Filter; canEdit: boolean; empty: string }) {
  const me = useMe().data, may = useCan(); const q = useList('time_entries', { filter, limit: 500, sort: 'started_at,created_at' }); const [edit, setEdit] = useState<Row | null>(null); const [gone, setGone] = useState<Row | null>(null); const del = useAction((id: string) => api.del(`/r/time_entries/${id}`), AFFECTED); const start = useAction((e: Row) => api.post('/time/start', { item_id: e.item_id ?? undefined, project_id: e.project_id ?? undefined, phase_id: e.phase_id ?? undefined, work_type_id: e.work_type_id ?? undefined, note: e.note ?? undefined, billable: e.billable }), AFFECTED)
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!q.data) return <Rows n={4} />; if (!q.data.data.length) return <Empty title={empty} className="py-8" />
  return <><ul className="card divide-y divide-line text-sm">{q.data.data.map((e) => { const own = e.user_id === me?.user.id, open = canEdit && !e.running && !['approved', 'invoiced'].includes(e.status) && !e.document_line_id; const l = e._labels ?? {}; return <li key={e.id} data-item={e.id} className="group flex min-h-13 items-center gap-3 px-3 py-2"><div className="min-w-0 flex-1"><p className="truncate font-medium">{e.note || l.item_id || l.project_id || <span className="font-normal text-ink-3">No description</span>}</p><p className="truncate text-xs text-ink-2">{[e.note ? l.item_id : null, l.item_id || e.note ? l.project_id : null, l.phase_id, l.work_type_id, e.started_at && `${clock(e.started_at)}${e.ended_at ? `–${clock(e.ended_at)}` : ''}`].filter(Boolean).join(' · ')}</p>{e.review_note && <p className="mt-1 rounded-md bg-warn-soft px-2 py-1 text-xs">{e.review_note}</p>}</div>{e.status === 'planned' && <Pill>Planned</Pill>}{!e.billable && <Pill>Not billable</Pill>}{e.status === 'approved' && <Pill color="var(--ok)">Approved</Pill>}{e.running ? <Pill color="var(--accent)">Running</Pill> : <span className="w-12 text-right font-medium">{hm(e.minutes)}</span>}<span className={cn('flex', !open && !own && 'invisible')}>{own && canEdit && !e.running && <IconButton data-action="time.entry-list.continue-with-a-timer" label="Continue with a timer" icon={Play} onClick={() => start.mutate(e)} />}{open && <><IconButton data-action="time.entry-list.edit" label="Edit" icon={Pencil} onClick={() => setEdit(e)} />{may('time', 'delete') && <IconButton data-action="time.entry-list.delete" label="Delete" icon={Trash2} onClick={() => setGone(e)} />}</>}</span></li> })}</ul>
    <EntryDialog open={!!edit} onOpenChange={() => setEdit(null)} row={edit} /><Confirm data-action="time.entry-list.delete-this-time-entry" open={!!gone} onOpenChange={() => setGone(null)} title="Delete this time entry?" body={`${hm(gone?.minutes)} will be removed.`} action="Delete entry" loading={del.isPending} onConfirm={() => del.mutate(gone!.id, { onSuccess: () => setGone(null) })} /></>
}
