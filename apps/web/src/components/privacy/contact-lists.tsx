'use client'
import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api, ApiError, type Page } from '@/lib/api'
import { useAction } from '@/lib/data'
import { ago } from '@/lib/format'
import { Button, ErrorState, FormField, Input, Skeleton } from '@/components/ui'
import { RecordTable } from '@/components/records'
import { Panel } from '../settings/parts'
type Restriction = { id: string; email: string | null; reason: string | null; created_at: string; records: number }
export function DoNotContact() {
  return <><Panel title="Do-not-contact list" body="These addresses get no notifications or automated messages. They still get messages about something they take part in, such as an invitation or an invoice."><RecordTable resource="suppressions" noun="entry" sort="email" formFields={['email', 'reason', 'note']} columns={[{ key: 'email', render: (r) => r.email ?? <span className="text-ink-3">Erased, still recognised</span> }, 'reason', 'note', { key: 'created_at', label: 'Added', render: (r) => ago(r.created_at) }]} empty={{ title: 'Nobody is on the list' }} /></Panel><Restrictions /></>
}
function Restrictions() {
  const q = useQuery({ queryKey: ['privacy-restrictions'], queryFn: () => api.get<Page<Restriction>>('/privacy/restrictions') }), [email, setEmail] = useState(''), add = useAction((e: string) => api.post('/privacy/restrictions', { email: e }), ['privacy-restrictions'], true), lift = useAction((id: string) => api.del(`/privacy/restrictions/${id}`), ['privacy-restrictions'])
  return <Panel title="Restricted people" body="Their records are kept but can’t be changed. Automations skip them and no messages go out."><form className="mb-4 flex flex-wrap items-end gap-2" onSubmit={(e) => { e.preventDefault(); add.mutate(email, { onSuccess: () => setEmail('') }) }}><FormField label="Email address" error={(add.error as ApiError | null)?.message} className="min-w-56 flex-1">{(p) => <Input data-action="privacy.contact-lists.email-address" {...p} type="email" value={email} onChange={(e) => setEmail(e.target.value)} />}</FormField><Button data-action="privacy.contact-lists.restrict" type="submit" disabled={!email.trim()} loading={add.isPending}>Restrict</Button></form>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-16" /> : !q.data.data.length ? <p className="text-sm text-ink-2">Nobody is restricted.</p> : <ul className="divide-y divide-line border-y border-line">{q.data.data.map((r) => <li key={r.id} data-item={r.id} className="flex items-center gap-3 py-2.5 text-sm"><div className="min-w-0 flex-1"><p className="truncate font-medium">{r.email ?? 'Address erased'}</p><p className="text-ink-2">{r.records} {r.records === 1 ? 'record' : 'records'}, {ago(r.created_at)}{r.reason && `. ${r.reason}`}</p></div><Button data-action="privacy.contact-lists.lift" loading={lift.isPending && lift.variables === r.id} onClick={() => lift.mutate(r.id)}>Lift</Button></li>)}</ul>}</Panel>
}
