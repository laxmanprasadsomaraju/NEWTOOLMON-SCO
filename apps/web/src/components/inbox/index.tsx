'use client'
import { inFront, usePlace } from '@/lib/panes'
import Link from 'next/link'
import { Archive, Check, CheckCheck, CircleHelp, Clock, MailOpen, X } from 'lucide-react'
import { useRouter, useSearchParams } from 'next/navigation'
import { useEffect, useRef, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { api, qs } from '@/lib/api'
import { useApprovals, type Approval } from '@/lib/approvals'
import { useAction, useSchema } from '@/lib/data'
import { ago, cn, date } from '@/lib/format'
import { recordUrl } from '@/lib/record-url'
import { useRows } from '@/lib/rows'
import { Button, buttonClass, Confirm, Empty, ErrorState, IconButton, Menu, PageFrame, Popover, Skeleton, StatusPill, Tabs, Textarea, UserAvatar } from '@/components/ui'
import { AskCard, OneAsk, useAsks } from '@/components/agents/requests'
import { inTab, snoozeTimes, type Note, type Tab } from './types'

const EMPTY: Record<Tab, [string, string]> = { all: ['Nothing here yet', 'Mentions, assignments and replies arrive here.'], unread: ["You're all caught up", 'New notifications land here first.'], mentions: ['No mentions', 'When someone writes @ and your name, it shows up here.'], assigned: ['Nothing assigned', 'Work given to you shows up here.'], snoozed: ['Nothing snoozed', 'Snooze a notification and it comes back when you asked.'], archive: ['The archive is empty', 'Archived notifications stay here.'], approvals: ['Nothing waits for you', 'Timesheets, time off, quotes, expenses and questions from workflows appear here.'] }
export function Inbox() {
  const router = useRouter(), params = useSearchParams(), tab = ((params.get('tab') as Tab) in EMPTY ? params.get('tab') : 'all') as Tab; const approvals = useApprovals(), asks = useAsks()
  const setTab = (t: string) => router.replace(t === 'all' ? '/inbox' : `/inbox?tab=${t}`)
  const tabs = [{ value: 'all', label: 'All' }, { value: 'unread', label: 'Unread' }, { value: 'mentions', label: 'Mentions' }, { value: 'assigned', label: 'Assigned' }, ...(approvals.allowed || !!asks.data?.length || tab === 'approvals' ? [{ value: 'approvals', label: 'Approvals', count: approvals.rows.length + (asks.data?.length ?? 0) }] : []), { value: 'snoozed', label: 'Snoozed' }, { value: 'archive', label: 'Archive' }]
  const all = useAction(() => api.post('/notifications/read', { all: true }), ['notifications'])
  return <PageFrame title="Inbox" actions={<Button data-action="inbox.mark-all-as-read" icon={CheckCheck} loading={all.isPending} onClick={() => all.mutate(undefined)}>Mark all as read</Button>}><Tabs data-action="inbox.tabs" value={tab} onChange={setTab} tabs={tabs} className="mb-3" />{tab === 'approvals' ? <Waiting a={approvals} asks={asks} at={params.get('approval')} request={params.get('request')} /> : <NoteList key={tab} tab={tab} />}</PageFrame>
}
function NoteList({ tab }: { tab: Tab }) {
  const router = useRouter(), qc = useQueryClient(), schema = useSchema().data?.resources, key = ['notifications', 'list', tab]
  const q = useRows<Note>(key, `/notifications${qs({ limit: 200, unread: tab === 'unread' || undefined, snoozed: tab === 'snoozed' || undefined, archived: tab === 'archive' || undefined })}`)
  // Opening an unread message marks it read; keep it listed until the tab is left so rows don't jump under the pointer.
  const [keep, setKeep] = useState<Set<string>>(new Set()), rows = (q.data ?? []).filter((n) => inTab(n, tab) || (keep.has(n.id) && !n.archived_at)); const [at, setAt] = useState(0), i = Math.min(at, Math.max(0, rows.length - 1)); const list = useRef<HTMLUListElement>(null)
  const edit = (id: string, patch: Partial<Note>) => qc.setQueryData<Note[]>(key, (o) => o?.map((n) => (n.id === id ? { ...n, ...patch } : n)))
  const read = useAction(({ id, on }: { id: string; on: boolean }) => api.post('/notifications/read', on ? { ids: [id] } : { ids: [id], read: false }), ['notifications']), archive = useAction((id: string) => api.post(`/notifications/${id}/archive`), ['notifications']), snooze = useAction(({ id, until }: { id: string; until: Date }) => api.post(`/notifications/${id}/snooze`, { until: until.toISOString() }), ['notifications'])
  const mark = (n: Note, on: boolean) => { setKeep((s) => new Set(s).add(n.id)); edit(n.id, { read_at: on ? new Date().toISOString() : null }); read.mutate({ id: n.id, on }) }
  const open = (n: Note) => { if (!n.read_at) mark(n, true); const url = n.url || (n.object_type && n.object_id ? recordUrl(n.object_type, n.object_id, schema) : null); if (url) router.push(url) }
  const file = (n: Note) => { setKeep((s) => { const x = new Set(s); x.delete(n.id); return x }); edit(n.id, { archived_at: new Date().toISOString() }); archive.mutate(n.id) }
  const later = (n: Note, until: Date) => { setKeep((s) => { const x = new Set(s); x.delete(n.id); return x }); edit(n.id, { snoozed_until: until.toISOString() }); snooze.mutate({ id: n.id, until }) }
  const place = usePlace(), keys = useRef<(e: KeyboardEvent) => void>(() => {})
  keys.current = (e) => {
    if (!inFront(place) || e.metaKey || e.ctrlKey || e.altKey || (e.target as HTMLElement).closest('input,textarea,[contenteditable=true],[role=menu],[role=dialog]')) return
    const n = rows[i], move = (to: number) => { e.preventDefault(); setAt(to); list.current?.querySelectorAll<HTMLElement>('[data-row]')[to]?.focus() }
    if (e.key === 'j' || e.key === 'ArrowDown') move(Math.min(i + 1, rows.length - 1)); else if (e.key === 'k' || e.key === 'ArrowUp') move(Math.max(i - 1, 0)); else if (!n) return; else if (e.key === 'e' && tab !== 'archive') file(n); else if (e.key === 'u') mark(n, !n.read_at)
  }
  useEffect(() => { const f = (e: KeyboardEvent) => keys.current(e); addEventListener('keydown', f); return () => removeEventListener('keydown', f) }, [])
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />
  if (q.isPending) return <div className="grid gap-2">{Array.from({ length: 7 }, (_, k) => <Skeleton key={k} className="h-13" />)}</div>
  if (!rows.length) return <Empty title={EMPTY[tab][0]} body={EMPTY[tab][1]} />
  return <><ul ref={list} className="card divide-y divide-line overflow-hidden">{rows.map((n, k) => <li key={n.id} data-item={n.id} className={cn('group flex items-center gap-1 pr-2', k === i && 'bg-hover')} onMouseEnter={() => setAt(k)}>
    <button data-action="inbox.back" data-row onClick={() => open(n)} onFocus={() => setAt(k)} className="flex min-w-0 flex-1 items-start gap-3 px-3 py-2.5 text-left -outline-offset-2"><span aria-label={n.read_at ? undefined : 'Unread'} className={cn('mt-1.5 size-2 shrink-0 rounded-full', n.read_at ? 'bg-transparent' : 'bg-signal')} /><span className="min-w-0 flex-1"><span className={cn('block truncate text-sm', !n.read_at && 'font-semibold')}>{n.title}</span>{n.body && <span className="line-clamp-2 text-sm text-ink-2">{n.body}</span>}{(n.count ?? 1) > 1 && <span className="block text-xs text-ink-3">{n.count} times{n.earlier?.length ? `. Before: ${n.earlier.slice(0, 3).map((e) => e.title).join('; ')}` : ''}</span>}</span><time dateTime={n.created_at} title={date(n.created_at, 'd MMM yyyy HH:mm')} className="shrink-0 pt-0.5 text-xs text-ink-3">{n.snoozed_until && tab === 'snoozed' ? `Back ${date(n.snoozed_until, 'EEE d MMM HH:mm')}` : ago(n.created_at)}</time></button>
    <div className="flex shrink-0"><IconButton data-action="inbox.mark-as-unread" label={n.read_at ? 'Mark as unread' : 'Mark as read'} icon={MailOpen} onClick={() => mark(n, !n.read_at)} className="max-sm:hidden" /><Why note={n} />{tab !== 'archive' && <><Menu align="end" trigger={<Button data-action="inbox.snooze" variant="ghost" size="icon" aria-label="Snooze" icon={Clock} />} items={snoozeTimes().map((t) => ({ act: 'inbox.option', label: t.label, shortcut: date(t.until, 'EEE HH:mm'), onSelect: () => later(n, t.until) }))} /><IconButton data-action="inbox.archive" label="Archive" icon={Archive} onClick={() => file(n)} /></>}</div></li>)}</ul>
    <p className="mt-3 text-xs text-ink-3 max-sm:hidden"><kbd className="font-mono">j</kbd> and <kbd className="font-mono">k</kbd> move, <kbd className="font-mono">Enter</kbd> opens, <kbd className="font-mono">e</kbd> archives, <kbd className="font-mono">u</kbd> marks unread</p></>
}
/** Why this came, and a way to hear less, without looking for the setting. */
function Why({ note }: { note: Note }) {
  const [open, setOpen] = useState(false), q = useQuery({ queryKey: ['notifications', 'why', note.id], enabled: open, queryFn: () => api.get<{ text: string; stops: { what: string; label: string }[] }>(`/notifications/${note.id}/why`) }), stop = useAction((what: string) => api.post(`/notifications/${note.id}/stop`, { what }), ['notifications', 'notification-settings', 'alerts'])
  return <Popover open={open} onOpenChange={setOpen} align="end" className="w-72 p-3" trigger={<Button data-action="inbox.why" variant="ghost" size="icon" aria-label="Why did I get this?" icon={CircleHelp} />}>{q.error ? <p className="text-sm text-danger">{q.error.message}</p> : !q.data ? <Skeleton className="h-16" /> : <div className="grid gap-2"><p className="text-sm">{q.data.text}</p>{stop.isSuccess ? <p role="status" className="text-sm text-ok">Done. You can change it back in your <Link data-action="inbox.why-settings" href="/settings/notifications" className="underline">notification settings</Link>.</p> : <ul className="grid gap-0.5 border-t border-line pt-2">{q.data.stops.map((s) => <li key={s.what} data-item={s.what}><button data-action="inbox.why-stop" data-item={s.what} disabled={stop.isPending} onClick={() => stop.mutate(s.what)} className="w-full rounded-md px-2 py-1.5 text-left text-sm hover:bg-hover">{s.label}</button></li>)}</ul>}</div>}</Popover>
}
type Decision = { id: string; title: string; status: string; mine: boolean; approvers: { user_id: string; name: string; decision: string | null; note: string | null; decided_at: string | null }[] }
/** A link to a question that is no longer open for this person says what became of it. */
function Answered({ id }: { id: string }) {
  const q = useQuery({ queryKey: ['notifications', 'approval', id], queryFn: () => api.get<Decision>(`/workflow-approvals/${id}`), retry: false }); if (q.isPending) return null
  if (!q.data) return <p className="card mb-3 p-3 text-sm text-ink-2">That question doesn&apos;t exist any more, or it isn&apos;t yours to answer.</p>
  return <section className="card mb-3 p-3 text-sm"><p className="flex items-center gap-2 font-medium">{q.data.title}<StatusPill status={q.data.status} /></p><ul className="mt-1 text-ink-2">{q.data.approvers.map((p) => <li key={p.user_id}>{p.name}: {p.decision ? `${p.decision}${p.decided_at ? `, ${ago(p.decided_at)}` : ''}` : 'no answer'}{p.note && `. “${p.note}”`}</li>)}</ul></section>
}
/** Questions of agents stand above the rest: something is waiting to go on. */
function Waiting({ a, asks, at, request }: { a: ReturnType<typeof useApprovals>; asks: ReturnType<typeof useAsks>; at: string | null; request: string | null }) {
  const rows = (asks.data ?? []).filter((r) => r.id !== request)
  return <>{request && <OneAsk key={request} id={request} />}{asks.error && <ErrorState error={asks.error} retry={() => asks.refetch()} />}{rows.length > 0 && <section className="mb-4"><h2 className="mb-2 text-sm">Your agents ask</h2><ul className="card divide-y divide-line overflow-hidden">{rows.map((r) => <AskCard key={r.id} r={r} />)}</ul></section>}{!(a.rows.length === 0 && !a.loading && !a.error && (rows.length || request)) && <ApprovalList a={a} at={at} />}</>
}
function ApprovalList({ a, at }: { a: ReturnType<typeof useApprovals>; at?: string | null }) {
  const [no, setNo] = useState<Approval | null>(null), [note, setNote] = useState(''); const noted = no?.kind === 'timesheet' || no?.kind === 'time_off' || no?.kind === 'workflow' || no?.kind === 'agreement' || no?.kind === 'document', gone = at && !a.loading && !a.rows.some((r) => r.id === at) ? <Answered id={at} /> : null
  if (a.error) return <ErrorState error={a.error} retry={a.retry} />
  if (a.loading) return <div className="grid gap-2">{Array.from({ length: 4 }, (_, k) => <Skeleton key={k} className="h-13" />)}</div>
  if (!a.rows.length) return <>{gone}<Empty title={EMPTY.approvals[0]} body={EMPTY.approvals[1]} /></>
  return <>{gone}<ul className="card divide-y divide-line overflow-hidden">{a.rows.map((r) => <li key={r.key} data-item={r.key} className={cn('flex flex-wrap items-center gap-3 px-3 py-2.5 hover:bg-hover', r.id === at && 'bg-accent-soft')}><UserAvatar id={r.who} size={28} /><Link data-action="inbox.open-title" href={r.url} className="min-w-40 flex-1"><span className="block truncate text-sm font-medium hover:underline">{r.title}</span><span className="block truncate text-sm text-ink-2">{r.detail}</span>{r.message && <span className="block text-sm whitespace-pre-wrap text-ink-2">{r.message}</span>}{r.due && <span className="block text-xs text-ink-3">Answer by {date(r.due, 'EEE d MMM, HH:mm')}</span>}</Link><div className="ml-auto flex gap-2">{r.look ? <Link data-action="inbox.review" href={r.url} className={buttonClass({ variant: 'primary' })}>Review</Link> : <><Button data-action="inbox.reject" icon={X} onClick={() => { setNote(''); setNo(r) }}>Reject</Button><Button data-action="inbox.approve" icon={Check} variant="primary" loading={a.decide.isPending && a.decide.variables?.a.key === r.key} onClick={() => a.decide.mutate({ a: r, ok: true })}>Approve</Button></>}</div></li>)}</ul>
    <Confirm data-action="inbox.approval-list.reject" open={!!no} onOpenChange={(v) => !v && setNo(null)} title={`Reject ${no?.title.toLowerCase() ?? ''}?`} action={no?.kind === 'document' ? 'Return to draft' : 'Reject'} loading={a.decide.isPending} onConfirm={() => no && a.decide.mutate({ a: no, ok: false, note: note.trim() || undefined }, { onSuccess: () => setNo(null) })} body={noted ? <Textarea data-action="inbox.reason" aria-label="Reason" autoFocus placeholder="What needs to change? They'll see this." value={note} onChange={(e) => setNote(e.target.value)} /> : no?.kind === 'document' ? 'It goes back to draft so the owner can change it.' : 'The person who submitted it will see it was rejected.'} /></>
}
