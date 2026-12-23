'use client'
import { Search } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { api, ApiError } from '@/lib/api'
import { useAction } from '@/lib/data'
import { cn } from '@/lib/format'
import { download, type Found, type Report } from '@/lib/privacy'
import { Button, Checkbox, Dialog, Empty, FormField, Input, Skeleton } from '@/components/ui'
import { Panel } from '../settings/parts'
import { EraseReport } from './report'
export function FindPerson() {
  const [email, setEmail] = useState(''), find = useAction((e: string) => api.post<Found>('/privacy/find', { email: e }), [], true), f = find.data, err = find.error as ApiError | null, [erase, setErase] = useState(false)
  const copy = useAction((format: 'json' | 'html') => download('/privacy/export', { email: f!.email, format }, `data.${format}`))
  return <Panel title="Find a person" body="Shows everything held about someone: their own records, records linked to them, and text that names them.">
    <form className="flex flex-wrap items-end gap-2" onSubmit={(e) => { e.preventDefault(); find.mutate(email) }}><FormField label="Email address" error={err?.message} className="min-w-56 flex-1">{(p) => <Input data-action="privacy.person.email-address" {...p} type="email" autoComplete="off" value={email} onChange={(e) => setEmail(e.target.value)} />}</FormField><Button data-action="privacy.person.find" type="submit" variant="primary" icon={Search} loading={find.isPending} disabled={!email.trim()} className={cn(err && 'mb-6')}>Find</Button></form>
    <div aria-live="polite" className="pt-5">{find.isPending ? <Skeleton className="h-40" /> : f && !f.found ? <Empty title="Nothing found" body={`Nothing here is tied to ${f.email}.`} /> : f && <div className="grid grid-cols-[minmax(0,1fr)] gap-4">
      <div className="flex flex-wrap items-start gap-3"><div className="min-w-48 flex-1"><p className="font-medium">{f.names.join(', ') || f.email}</p><p className="text-sm text-ink-2">{[f.names.length ? f.email : null, f.member && 'member of this organisation', f.restricted && 'restricted', f.do_not_contact && 'on the do-not-contact list'].filter(Boolean).join(', ')}</p></div><Button data-action="privacy.person.copy-to-read" loading={copy.isPending && copy.variables === 'html'} onClick={() => copy.mutate('html')}>Copy to read</Button><Button data-action="privacy.person.copy-as-data" loading={copy.isPending && copy.variables === 'json'} onClick={() => copy.mutate('json')}>Copy as data</Button><Button data-action="privacy.person.erase" variant="danger" onClick={() => setErase(true)}>Erase…</Button></div>
      <ul className="divide-y divide-line border-y border-line text-sm">{f.tables.map((t) => <li key={t.table} className="py-2.5"><div className="flex flex-wrap gap-x-3"><span className="min-w-40 flex-1 font-medium">{t.label}</span><span className="text-ink-2">{[t.about && `${t.about} about them`, t.linked && `${t.linked} linked`, t.mentions && `${t.mentions} naming them`].filter(Boolean).join(', ')}</span></div>{t.sample.length > 0 && <p className="mt-0.5 truncate text-ink-2">{t.sample.map((s, i) => <span key={s.id} data-item={s.id}>{i > 0 && ', '}{s.url !== '/' ? <Link data-action="privacy.person.untitled" href={s.url} className="hover:underline">{s.title || 'Untitled'}</Link> : s.title || 'Untitled'}</span>)}</p>}</li>)}</ul>
      {f.notes.map((n) => <p key={n} className="text-sm text-ink-2">{n}</p>)}{erase && <Erase email={f.email!} onClose={() => { setErase(false); find.mutate(f.email!) }} />}
    </div>}</div>
  </Panel>
}
function Erase({ email, onClose }: { email: string; onClose: () => void }) {
  const look = useAction(() => api.post<Report>('/privacy/erase-preview', { email }), [], true), run = useAction(() => api.post<Report>('/privacy/erase', { email, confirm: true }), ['contacts', 'companies', 'suppressions', 'privacy_requests'], true), [sure, setSure] = useState(false), [asked, setAsked] = useState(false)
  if (!asked) { setAsked(true); queueMicrotask(() => look.mutate(undefined)) }
  const error = (run.error ?? look.error) as ApiError | null
  return <Dialog data-action="privacy.person.erased" open onOpenChange={onClose} title={run.data ? 'Erased' : 'Erase this person'} description={run.data ? undefined : email} footer={run.data ? <Button data-action="privacy.person.done" variant="primary" onClick={onClose}>Done</Button> : <><Button data-action="privacy.person.cancel" onClick={onClose}>Cancel</Button><Button data-action="privacy.person.erase-for-good" variant="danger" disabled={!sure || !look.data} loading={run.isPending} onClick={() => run.mutate(undefined)}>Erase for good</Button></>}>
    {error && <p role="alert" className="mb-3 rounded-md bg-danger-soft px-3 py-2 text-sm text-danger">{error.message}</p>}{run.data ? <EraseReport report={run.data} /> : look.data ? <div className="grid gap-4"><p className="text-sm">This is what would happen. Nothing has changed yet.</p><EraseReport report={look.data} /><div className="flex items-center gap-2 text-sm"><Checkbox data-action="privacy.person.i-have-read-this-and-know" checked={sure} onChange={setSure} label="I have read this and know it can’t be undone" /><span aria-hidden>I have read this and know it can’t be undone</span></div></div> : !error && <Skeleton className="h-48" />}
  </Dialog>
}
