'use client'
import { useEffect, useState } from 'react'
import { api, ApiError, type Row } from '@/lib/api'
import { useAction } from '@/lib/data'
import { hm, iso, parseDuration } from '@/lib/format'
import { Button, Checkbox, Dialog, FormField, Input, Textarea } from '@/components/ui'
import { RefPicker } from '@/components/records'
import { AFFECTED } from './use-week'

/** One time entry, with duration typed the way people say it. */
export function EntryDialog({ open, onOpenChange, row, defaults }: { open: boolean; onOpenChange: (v: boolean) => void; row?: Row | null; defaults?: Record<string, unknown> }) {
  const [v, setV] = useState<Row>({} as Row); const [t, setT] = useState(''); useEffect(() => { if (open) { setV((row ? { ...row } : { date: iso(new Date()), billable: true, ...defaults }) as Row); setT(row ? hm(row.minutes) : ''); go.reset() } }, [open, row?.id]) // eslint-disable-line react-hooks/exhaustive-deps
  const minutes = parseDuration(t); const set = (p: object) => setV((s) => ({ ...s, ...p }) as Row)
  const go = useAction(() => { const b = { date: v.date, minutes, item_id: v.item_id ?? null, project_id: v.project_id ?? null, phase_id: v.phase_id ?? null, work_type_id: v.work_type_id ?? null, note: v.note || null, billable: !!v.billable, ...(v.user_id && { user_id: v.user_id }) }; if (!row) return api.post('/r/time_entries', Object.fromEntries(Object.entries(b).filter(([, x]) => x !== null))); return api.patch(`/r/time_entries/${row.id}`, Object.fromEntries(Object.entries(b).filter(([k, x]) => x !== (row[k] ?? null)))) }, AFFECTED, true)
  const err = go.error instanceof ApiError ? go.error : null; const ok = !!minutes && !!v.date; const submit = () => { if (ok && !go.isPending) go.mutate(undefined, { onSuccess: () => onOpenChange(false) }) }; const label = (k: string) => (row && v[k] === row[k] ? row._labels?.[k] : v._labels?.[k])
  return <Dialog open={open} onOpenChange={onOpenChange} title={row ? 'Edit time entry' : 'Add time'} footer={<><Button onClick={() => onOpenChange(false)}>Cancel</Button><Button variant="primary" disabled={!ok} loading={go.isPending} onClick={submit}>{row ? 'Save changes' : 'Add time'}</Button></>}><form className="grid gap-3 sm:grid-cols-2" onSubmit={(e) => { e.preventDefault(); submit() }}>{go.error && <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger sm:col-span-2">{go.error.message}</p>}
    <FormField label="Time" required hint="1:30, 1.5 or 1h30m" error={t && minutes === null ? 'Try 1:30, 1.5 or 1h30m' : err?.field === 'minutes' ? err.message : undefined}>{(p) => <Input {...p} autoFocus value={t} onChange={(e) => setT(e.target.value)} />}</FormField><FormField label="Date">{(p) => <Input {...p} type="date" value={v.date ?? ''} onChange={(e) => set({ date: e.target.value })} />}</FormField>
    <FormField label="Task">{(p) => <RefPicker {...p} resource="items" value={v.item_id} label={label('item_id')} onChange={(item_id) => set({ item_id })} />}</FormField><FormField label="Project">{(p) => <RefPicker {...p} resource="projects" value={v.project_id} label={label('project_id')} onChange={(project_id) => set({ project_id, phase_id: null })} />}</FormField>
    {v.project_id && <FormField label="Phase">{(p) => <RefPicker {...p} resource="project_phases" filter={{ field: 'project_id', op: 'eq', value: v.project_id }} value={v.phase_id} label={label('phase_id')} onChange={(phase_id) => set({ phase_id })} />}</FormField>}<FormField label="Type of work">{(p) => <RefPicker {...p} resource="work_types" value={v.work_type_id} label={label('work_type_id')} onChange={(work_type_id) => set({ work_type_id })} />}</FormField>
    <FormField label="Note" className="sm:col-span-2">{(p) => <Textarea {...p} rows={2} value={v.note ?? ''} onChange={(e) => set({ note: e.target.value })} />}</FormField><label className="flex items-center gap-2 text-sm"><Checkbox checked={!!v.billable} onChange={(billable) => set({ billable })} label="Billable" />Billable</label><button type="submit" className="hidden" /></form></Dialog>
}
