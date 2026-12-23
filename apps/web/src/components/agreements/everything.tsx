'use client'
import { useQuery } from '@tanstack/react-query'
import { Plus } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import { useCan, useSchema } from '@/lib/data'
import { ago, date, iso, money, shortDate, cn, human } from '@/lib/format'
import { recordUrl } from '@/lib/record-url'
import { Button, ErrorState, Menu, StatusPill } from '@/components/ui'
import { RecordDialog } from '@/components/records'
import { Rows, Section, Stats } from '@/components/business'
import { AgreementStatus } from './list-page'
import { NewAgreement, type Start } from './new-agreement'

type Item = { id: string; type: string; title: string; url?: string | null }
export type Context = { links: { key: string; name: string; items: Item[] }[]; open: { type: string; id: string; title: string; why: string; due?: string | null }[]; agreements: Row[]; money?: Record<string, string | number> & { currency: string }; people: Row[]; recent: Row[]; actions: { name: string; why_not?: string }[] }
/** All that hangs together with one record: what is open, what is agreed, money, people, and what it is linked to. */
export function Everything({ type, id, start }: { type: 'company' | 'deal' | 'project'; id: string; start: Start }) {
  const can = useCan(), resources = useSchema().data?.resources ?? [], q = useQuery({ queryKey: ['context', type, id], queryFn: () => api.get<Context>(`/context/${type}/${id}`) }), [add, setAdd] = useState<'agreement' | 'room' | null>(null), today = iso(new Date()), c = q.data
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!c) return <Rows n={6} />
  const m = c.money, cash = (k: string) => money(m?.[k] ?? 0, m?.currency), write = can('agreements', true), links = c.links.map((l) => ({ ...l, items: l.items.filter((x) => x.type !== 'time_entry') })).filter((l) => l.items.length)
  return <div className="grid grid-cols-1 gap-6">{m && <Stats items={[{ label: 'Quotes open', value: cash('quoted_open') }, { label: 'Accepted', value: cash('accepted') }, { label: 'Invoiced', value: cash('invoiced') }, { label: 'Outstanding', value: cash('outstanding') }, Number(m.overdue) > 0 && { label: 'Overdue', value: cash('overdue'), tone: 'danger' }]} />}
    <div className="grid grid-cols-1 gap-6 xl:grid-cols-[minmax(0,1fr)_340px]"><div className="grid min-w-0 grid-cols-1 content-start gap-6">
      <Section title="Still open">{c.open.length ? <ul className="card divide-y divide-line">{c.open.map((o) => { const url = recordUrl(o.type, o.id, resources), late = !!o.due && o.due < today; return <li key={`${o.type}${o.id}`} className="flex items-center gap-3 px-3 py-2 text-sm"><span className="min-w-0 flex-1 truncate">{url ? <Link href={url} className="font-medium hover:underline">{o.title}</Link> : o.title}</span><span className={cn('shrink-0 text-xs text-ink-2', late && 'text-danger')}>{o.why}{o.due && `, ${shortDate(o.due)}`}</span></li> })}</ul> : <p className="text-sm text-ink-2">Nothing is waiting.</p>}</Section>
      {can('agreements') && <Section title="Agreements" actions={write && <Menu align="end" trigger={<Button icon={Plus}>New</Button>} items={[{ label: 'Agreement', onSelect: () => setAdd('agreement') }, { label: 'Room for the client', onSelect: () => setAdd('room') }]} />}>{c.agreements.length ? <ul className="card divide-y divide-line">{c.agreements.map((a) => <li key={a.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2 text-sm"><Link href={`/agreements/${a.id}`} className="min-w-40 flex-1 truncate font-medium hover:underline">{a.title}</Link>{(a.waiting_for as string[])?.length > 0 && <span className="truncate text-xs text-ink-2">Waiting for {(a.waiting_for as string[]).join(', ')}</span>}{a.end_date && <span className="text-xs text-ink-2">Ends {date(a.end_date)}</span>}<AgreementStatus row={a as never} /></li>)}</ul> : <p className="text-sm text-ink-2">Nothing has been sent for signature.</p>}</Section>}
      {links.length > 0 && <Section title="Linked to"><dl className="grid gap-3 text-sm">{links.map((l) => <div key={l.key} className="grid gap-1 sm:grid-cols-[9rem_minmax(0,1fr)]"><dt className="text-ink-2">{l.name}</dt><dd className="flex flex-wrap gap-x-3 gap-y-1">{l.items.slice(0, 12).map((x) => { const url = x.url ?? recordUrl(x.type, x.id, resources); return url ? <Link key={x.id} href={url} className="max-w-full truncate hover:underline">{x.title}</Link> : <span key={x.id}>{x.title}</span> })}{l.items.length > 12 && <span className="text-ink-3">and {l.items.length - 12} more</span>}</dd></div>)}</dl></Section>}</div>
      <div className="grid min-w-0 grid-cols-1 content-start gap-6">{c.people.length > 0 && <Section title="People"><ul className="card divide-y divide-line">{c.people.map((p) => <li key={`${p.type}${p.id}`} className="px-3 py-2 text-sm"><p className="truncate font-medium">{p.type === 'contact' ? <Link href={`/contacts?contact=${p.id}`} className="hover:underline">{p.name}</Link> : p.name}</p><p className="truncate text-xs text-ink-2">{[p.type === 'user' ? 'Your team' : 'Client', p.role, p.email].filter(Boolean).join(', ')}</p></li>)}</ul></Section>}
        {c.recent.length > 0 && <Section title="Lately"><ol className="grid gap-2 text-sm">{c.recent.slice(0, 10).map((e) => <li key={e.id}><span className="text-ink-2">{e.actor_name ?? 'Keystead'} {human(e.verb).toLowerCase()} {human(e.object_type).toLowerCase()}</span> {e.title}<span className="block text-xs text-ink-3">{ago(e.at)}</span></li>)}</ol></Section>}</div></div>
    <NewAgreement open={add === 'agreement'} onOpenChange={() => setAdd(null)} start={start} /><RecordDialog resource="rooms" open={add === 'room'} onOpenChange={() => setAdd(null)} fields={['name', 'welcome']} defaults={{ company_id: start.company_id, deal_id: start.deal_id, name: start.title ?? '' }} /></div>
}
