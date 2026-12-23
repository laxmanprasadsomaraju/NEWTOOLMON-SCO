'use client'
import { useQuery } from '@tanstack/react-query'
import { Plus } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api, ApiError, type Row } from '@/lib/api'
import { useAction, useList, useMe, useSave } from '@/lib/data'
import { date } from '@/lib/format'
import { ANSWER, daysUntil, dueText, kindLabel, KINDS, type Place, type Report, type RuleKind } from '@/lib/privacy'
import { Button, Dialog, Empty, ErrorState, FormField, Input, Pill, Select, Skeleton, Switch, Tabs, Textarea } from '@/components/ui'
import { CopyField } from '../settings/invite-dialog'
import { Panel, Setting } from '../settings/parts'
import { EraseReport } from './report'
export const useOptions = () => useQuery({ queryKey: ['privacy-options'], queryFn: () => api.get<{ places: Place[]; retention: RuleKind[] }>('/privacy/options'), staleTime: Infinity })
export function Requests() {
  const [show, setShow] = useState('open'), [add, setAdd] = useState(false), [open, setOpen] = useState<Row | null>(null)
  const q = useList('privacy_requests', { filter: show === 'open' ? { field: 'status', op: 'eq', value: 'open' } : { field: 'status', op: 'in', value: ['done', 'refused'] }, sort: show === 'open' ? 'due_date' : '-completed_at', limit: 100 }), rows = q.data?.data ?? []
  return <><Panel title="Requests from people" body="Someone can ask what you hold about them, or ask you to correct, erase or stop using it. A due date is set from the place they live in; you can change it." actions={<Button variant="primary" icon={Plus} onClick={() => setAdd(true)}>Enter a request</Button>}>
    <Tabs value={show} onChange={setShow} tabs={[{ value: 'open', label: 'Open' }, { value: 'closed', label: 'Answered' }]} />
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : q.isPending ? <Skeleton className="mt-3 h-40" /> : !rows.length ? <Empty title={show === 'open' ? 'No open requests' : 'Nothing answered yet'} body={show === 'open' ? 'Requests appear here once the person has confirmed their address.' : undefined} /> :
      <ul className="divide-y divide-line border-b border-line">{rows.map((r) => <li key={r.id}><button type="button" onClick={() => setOpen(r)} className="flex w-full flex-wrap items-center gap-x-3 gap-y-1 px-1 py-2.5 text-left text-sm hover:bg-hover"><span className="min-w-48 flex-1"><span className="block font-medium">{kindLabel(r.kind)}</span><span className="block truncate text-ink-2">{r.subject_email ?? 'Address erased'}{r.subject_name && `, ${r.subject_name}`}</span></span>{r.status === 'open' ? <span className="text-right"><Pill color={daysUntil(r.due_date) < 0 ? '#c4342d' : daysUntil(r.due_date) <= 7 ? '#b98900' : '#6f7872'}>{dueText(r.due_date)}</Pill><span className="block pt-0.5 text-xs text-ink-3">{date(r.due_date)}</span></span> : <span className="text-right text-ink-2">{r.status === 'done' ? 'Done' : 'Refused'}<span className="block text-xs text-ink-3">{date(r.completed_at)}</span></span>}</button></li>)}</ul>}
  </Panel><FormSettings /><AddRequest open={add} onClose={() => setAdd(false)} />{open && <Answer r={open} onClose={() => setOpen(null)} />}</>
}
function FormSettings() {
  const org = useMe().data?.org as ({ slug: string; settings?: { privacy?: Record<string, unknown> } & Record<string, unknown> } | undefined), save = useAction((form: boolean) => api.patch('/org', { settings: { ...org?.settings, privacy: { ...org?.settings?.privacy, form } } }), ['me'])
  const [origin, setOrigin] = useState(''); useEffect(() => setOrigin(window.location.origin), [])
  if (!org) return null; const on = org.settings?.privacy?.form !== false
  return <Panel title="Public request page" body="Put this address in your privacy notice. Nobody sees anything about a person before a code sent to that person’s address is entered."><Setting label="Take requests on this page" hint="When off, enter requests yourself."><Switch checked={on} label="Take requests on this page" disabled={save.isPending} onChange={(v) => save.mutate(v)} /></Setting>{on && <CopyField label="Address of the request page" value={`${origin}/privacy/${org.slug}`} />}</Panel>
}
function AddRequest({ open, onClose }: { open: boolean; onClose: () => void }) {
  const save = useSave('privacy_requests', true), places = useOptions().data?.places ?? [], [v, setV] = useState<Record<string, string | null>>({ kind: 'access' }), set = (k: string) => (x: string | null) => setV((s) => ({ ...s, [k]: x || null })), err = save.error as ApiError | null, at = (f: string) => (err?.field === f ? err.message : undefined)
  const go = () => save.mutate(v as Partial<Row>, { onSuccess: () => { setV({ kind: 'access' }); onClose() } })
  return <Dialog open={open} onOpenChange={onClose} title="Enter a request" description="For one that came by mail, phone or letter. Make sure it is really them before you answer." footer={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" loading={save.isPending} onClick={go}>Save request</Button></>}><form className="grid gap-3 sm:grid-cols-2" onSubmit={(e) => { e.preventDefault(); go() }}>
    {err && !['subject_email', 'place', 'received_on', 'due_date', 'kind'].includes(err.field ?? '') && <p role="alert" className="text-sm text-danger sm:col-span-2">{err.message}</p>}
    <FormField label="Email" required error={at('subject_email')}>{(p) => <Input {...p} type="email" value={v.subject_email ?? ''} onChange={(e) => set('subject_email')(e.target.value)} />}</FormField><FormField label="Name">{(p) => <Input {...p} value={v.subject_name ?? ''} onChange={(e) => set('subject_name')(e.target.value)} />}</FormField>
    <FormField label="What they ask" required error={at('kind')}>{(p) => <Select {...p} value={v.kind} options={KINDS} onChange={set('kind')} />}</FormField><FormField label="Where they live" error={at('place')}>{(p) => <Select {...p} clearable placeholder="Not known" value={v.place} options={places.map((x) => ({ value: x.code, label: x.name, hint: `${x.request_days} days` }))} onChange={set('place')} />}</FormField>
    <FormField label="Received" error={at('received_on')} hint="Today if left empty">{(p) => <Input {...p} type="date" value={v.received_on ?? ''} onChange={(e) => set('received_on')(e.target.value)} />}</FormField><FormField label="Due" error={at('due_date')} hint="Set from the place if left empty">{(p) => <Input {...p} type="date" value={v.due_date ?? ''} onChange={(e) => set('due_date')(e.target.value)} />}</FormField>
    <FormField label="What they wrote" className="sm:col-span-2">{(p) => <Textarea {...p} value={v.message ?? ''} onChange={(e) => set('message')(e.target.value)} />}</FormField><button type="submit" className="hidden" />
  </form></Dialog>
}
function Answer({ r, onClose }: { r: Row; onClose: () => void }) {
  const [note, setNote] = useState(''), [refuse, setRefuse] = useState(false), [due, setDue] = useState<string>(r.due_date), a = ANSWER[r.kind]!, live = r.status === 'open', erase = live && r.kind === 'erase', place = useOptions().data?.places.find((p) => p.code === r.place)
  const preview = useQuery({ queryKey: ['erase-preview', r.id], queryFn: () => api.post<Report>('/privacy/erase-preview', { email: r.subject_email }), enabled: erase, retry: false, gcTime: 0 }), touched = ['privacy_requests', 'suppressions', 'privacy-restrictions', 'contacts']
  const go = useAction(() => refuse ? api.post(`/privacy/requests/${r.id}/refuse`, { reason: note }) : api.post(`/privacy/requests/${r.id}/carry-out`, { confirm: erase, note: note || undefined }), touched, true), move = useSave('privacy_requests'), error = go.error as ApiError | null
  return <Dialog open onOpenChange={onClose} title={kindLabel(r.kind)} description={r.subject_email ?? 'Address erased'} footer={!live ? <Button onClick={onClose}>Close</Button> : <><Button className="mr-auto" onClick={() => { setRefuse(!refuse); go.reset() }}>{refuse ? 'Back' : 'Refuse'}</Button><Button onClick={onClose}>Cancel</Button><Button variant={refuse || erase ? 'danger' : 'primary'} disabled={!refuse && erase && !preview.data} loading={go.isPending} onClick={() => go.mutate(undefined, { onSuccess: onClose })}>{refuse ? 'Refuse and tell them' : a.action}</Button></>}>
    <div className="grid gap-4 text-sm"><dl className="grid grid-cols-[7rem_1fr] gap-x-3 gap-y-1.5">{r.subject_name && <><dt className="text-ink-2">Name</dt><dd>{r.subject_name}</dd></>}<dt className="text-ink-2">Received</dt><dd>{date(r.received_on)}{r.source === 'form' ? ', on the public page' : ', entered by hand'}</dd><dt className="text-ink-2">Address</dt><dd>{r.confirmed_at ? 'Confirmed with an emailed code' : 'Not confirmed. Check who it is before you answer.'}</dd>{place && <><dt className="text-ink-2">Lives in</dt><dd>{place.name}{!place.checked && <span className="block text-ink-3">{place.note}</span>}</dd></>}<dt className="text-ink-2">Due</dt><dd>{live ? <Input type="date" aria-label="Due date" className="w-44" value={due} onChange={(e) => { if (e.target.value) { setDue(e.target.value); move.mutate({ id: r.id, due_date: e.target.value }) } }} /> : date(r.due_date)}</dd></dl>
      {r.message && <div><p className="mb-1 text-ink-2">They wrote</p><p className="rounded-md bg-sunken px-3 py-2 whitespace-pre-wrap">{r.message}</p></div>}
      {!live ? <div><p className="font-medium">{r.status === 'done' ? 'Done' : 'Refused'} on {date(r.completed_at)}</p>{r.decision && <p className="mt-1 whitespace-pre-wrap text-ink-2">{r.decision}</p>}</div> : <>
        {!refuse && <p>{a.what}</p>}{!refuse && erase && (preview.error ? <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-danger">{preview.error.message}</p> : preview.data ? <EraseReport report={preview.data} /> : <Skeleton className="h-32" />)}
        <FormField label={refuse ? 'Why, in words they will understand' : 'Message to them'} required={refuse || r.kind === 'rectify'} error={error?.message} hint="They get this by email.">{(p) => <Textarea {...p} value={note} onChange={(e) => setNote(e.target.value)} />}</FormField></>}
    </div></Dialog>
}
