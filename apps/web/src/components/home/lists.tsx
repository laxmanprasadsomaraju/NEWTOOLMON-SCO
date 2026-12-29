'use client'
import { Check, X } from 'lucide-react'
import Link from 'next/link'
import { type Row } from '@/lib/api'
import { useApprovals } from '@/lib/approvals'
import { useList, useMe } from '@/lib/data'
import { ago, compactMoney, hm, money, shortDate } from '@/lib/format'
import { useRows } from '@/lib/rows'
import { Icon } from '@/components/icon'
import { useBoards } from '@/components/shell'
import { buttonClass, IconButton, StatusPill, UserAvatar } from '@/components/ui'
import { RowLink, Rows, Section } from './section'
import { useFinance } from '@/components/business'
import { useChase } from '@/components/finance/chase'
import { useReady } from '@/components/finance/ready'
import type { Note } from '@/components/inbox/types'

const isWarn = { and: [{ field: 'status', op: 'in' as const, value: ['active', 'planned'] }, { field: 'health', op: 'in' as const, value: ['at_risk', 'off_track'] }] }
export function Notes() {
  const q = useRows<Note>(['notifications', 'home'], '/notifications?unread=true&limit=5')
  return <Section title="Unread" href="/inbox" more="Inbox"><Rows q={q} empty="You're all caught up.">{(n) => <li key={n.id}><RowLink href={n.url || '/inbox'}><span className="size-1.5 shrink-0 rounded-full bg-signal" /><span className="min-w-0 flex-1 truncate">{n.title}</span><span className="shrink-0 text-xs text-ink-3">{ago(n.created_at)}</span></RowLink></li>}</Rows></Section>
}
export function Favourites() {
  const q = useList('favorites', { limit: 20 }); return <Section title="Favourites"><Rows q={{ ...q, data: q.data?.data }} empty="Star a board, doc or record and it stays within reach here." count={2}>{(f) => <li key={f.id}><RowLink href={f.url || '/home'}><Icon name="star" className="size-4 text-ink-3" /><span className="truncate">{f.label || 'Untitled'}</span></RowLink></li>}</Rows></Section>
}
export function Recent() {
  const boards = useBoards(), docs = useList('docs', { sort: '-updated_at', limit: 8, filter: { field: 'kind', op: 'in', value: ['doc', 'canvas'] } })
  type Hit = { id: string; name: string; icon: string; color?: string; at: string; href: string }
  const rows: Hit[] = [...(boards.data ?? []).map((b): Hit => ({ id: b.id, name: b.name, icon: b.icon || 'table', color: b.color, at: b.updated_at ?? '', href: `/boards/${b.id}` })), ...(docs.data?.data ?? []).map((d): Hit => ({ id: d.id, name: d.title || 'Untitled', icon: d.kind === 'canvas' ? 'pen-tool' : 'file-text', at: d.updated_at ?? '', href: d.kind === 'canvas' ? `/canvas/${d.id}` : `/docs/${d.id}` }))].sort((a, b) => b.at.localeCompare(a.at)).slice(0, 8)
  return <Section title="Recently updated" href="/boards" more="All boards"><Rows q={{ data: boards.data && docs.data ? rows : undefined, error: boards.error ?? docs.error, isPending: boards.isPending || docs.isPending, refetch: () => { void boards.refetch(); void docs.refetch() } }} empty="Boards and docs you work on will show up here.">{(r) => <li key={r.id}><RowLink href={r.href}><Icon name={r.icon} color={r.color} className="size-4 shrink-0" /><span className="min-w-0 flex-1 truncate">{r.name}</span><span className="shrink-0 text-xs text-ink-3">{ago(r.at)}</span></RowLink></li>}</Rows></Section>
}
export function Approvals() {
  const a = useApprovals(); if (!a.allowed || (!a.lead && !a.rows.length)) return null
  return <Section title="Waiting for your approval" href="/inbox?tab=approvals" end={a.rows.length > 0 && <span className="text-xs text-ink-3">{a.rows.length}</span>}><Rows q={{ data: a.loading ? undefined : a.rows.slice(0, 5), isPending: a.loading, error: a.error, refetch: a.retry }} empty="Nothing needs your sign-off." count={2}>{(r) => <li key={r.key} data-item={r.key} className="flex items-center pr-1.5"><div className="min-w-0 flex-1"><RowLink href={r.url}><UserAvatar id={r.who} size={20} /><span className="min-w-0 truncate">{r.title}</span><span className="truncate text-xs text-ink-3">{r.detail}</span></RowLink></div>{r.look ? <Link data-action="home.lists.review" href={r.url} className={buttonClass({ size: 'sm' })}>Review</Link> : <><IconButton data-action="home.lists.approve" label="Approve" icon={Check} disabled={a.decide.isPending} onClick={() => a.decide.mutate({ a: r, ok: true })} /><IconButton data-action="home.lists.reject" label="Reject" icon={X} disabled={a.decide.isPending} onClick={() => a.decide.mutate({ a: r, ok: false })} /></>}</li>}</Rows></Section>
}
export function Overdue() {
  const q = useChase(), v = q.data, rows = v?.late ?? []
  return <Section title="Overdue invoices" href="/to-chase" end={<span className="flex gap-2 text-xs">{!!v?.send.length && <span className="text-ink-2">{v.send.length} to send</span>}{rows.length > 0 && <span className="text-danger">{compactMoney(v!.totals.late, v!.currency)}</span>}</span>}><Rows q={{ ...q, data: v && rows.slice(0, 5) }} empty="No invoice is past its due date." count={3}>{(r: Row) => <li key={r.id}><RowLink href={`/documents/${r.id}`}><span className="shrink-0 font-medium">{r.number}</span><span className="min-w-0 flex-1 truncate text-ink-2">{r.company_name}</span><span className="text-xs text-ink-3">{r.promise === 'broken' ? 'promise passed' : shortDate(r.due_date)}</span><span>{money(r.balance, r.currency)}</span></RowLink></li>}</Rows></Section>
}
/** For whoever invoices, and for people who run a project. Nobody else has rows here, so nobody else sees it. */
export function ReadyToInvoice() {
  const q = useReady(), v = q.data, rows = v?.projects ?? []; if (v ? !rows.length : !q.error) return null
  return <Section title="Ready to invoice" href="/ready-to-invoice" end={v?.money && <span className="text-xs text-ink-2">{compactMoney(v.totals.amount, v.currency)}</span>}><Rows q={{ ...q, data: rows.slice(0, 5) }} empty="Nothing to invoice." count={3}>{(r) => <li key={r.project_id}><RowLink href="/ready-to-invoice"><span className="min-w-0 flex-1 truncate font-medium">{r.name}</span>{r.blocked.length > 0 && <span className="shrink-0 text-xs text-warn">{r.blocked.length} in the way</span>}<span className="shrink-0">{!r.ready.any ? '–' : v!.money ? money(r.ready.amount, r.currency) : hm(r.ready.minutes)}</span></RowLink></li>}</Rows></Section>
}
function ExpectedLink() { return useFinance().see ? <Link data-action="home.lists.expected" href="/reports/expected" className="text-xs text-ink-2 hover:underline">Expected margins</Link> : null }
export function AtRisk() {
  const q = useList('projects', { filter: isWarn, sort: 'due_date', limit: 6 })
  return <Section title="Projects to watch" href="/projects" end={<ExpectedLink />}><Rows q={{ ...q, data: q.data?.data }} empty="Every running project is on track." count={3}>{(r) => <li key={r.id}><RowLink href={`/projects/${r.id}`}><span className="min-w-0 flex-1 truncate font-medium">{r.name}</span><span className="text-xs text-ink-3">{shortDate(r.due_date)}</span><StatusPill status={r.health} /></RowLink></li>}</Rows></Section>
}
/** The projects someone runs, was put on, or has open work in, with what they are there for. */
export function MyProjects() {
  const me = useMe().data!.user.id, q = useList('projects', { filter: { and: [{ field: 'mine', op: 'eq', value: true }, { field: 'status', op: 'in', value: ['planned', 'active', 'on_hold'] }] }, sort: 'due_date', limit: 6 }), seats = useList('project_members', { filter: { field: 'user_id', op: 'eq', value: me }, limit: 1000 })
  const role = (r: Row) => seats.data?.data.find((s) => s.project_id === r.id)?._labels?.job_role_id ?? (r.manager_id === me ? 'Manager' : '')
  return <Section title="My projects" href="/projects?show=mine"><Rows q={{ ...q, data: q.data?.data }} empty="Projects show up here once you are put on one." count={3}>{(r) => <li key={r.id}><RowLink href={`/projects/${r.id}`}><span className="min-w-0 flex-1 truncate font-medium">{r.name}<span className="ml-2 font-normal text-ink-3">{r._labels?.company_id}</span></span><span className="text-xs text-ink-2">{role(r)}</span><span className="text-xs text-ink-3">{shortDate(r.due_date)}</span><StatusPill status={r.health} /></RowLink></li>}</Rows></Section>
}
