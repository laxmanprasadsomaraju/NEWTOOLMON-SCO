'use client'
import { Check, ChevronDown, Mail, Paperclip, PenLine, Reply } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { api, type Row } from '@/lib/api'
import { useAction, useCan } from '@/lib/data'
import { cn, date } from '@/lib/format'
import { Button, buttonClass, Empty, ErrorState } from '@/components/ui'
import { Rows } from '@/components/business'
import { connect, MAIL, nameOf, together, useMailboxes, type About, type Letter } from './mail'
import { Write } from './write'

type Page = { data: Letter[]; addresses: string[]; mailboxes: { id: string; email?: string; next?: string | null; error?: string }[] }
const query = (a: Record<string, string | undefined>) => new URLSearchParams(Object.entries(a).filter((x): x is [string, string] => !!x[1])).toString()
/** One's own mail with a client. It is read from the mailbox when this opens, and only the person whose mailbox it is sees it. */
export function Emails({ about, to }: { about: About; to?: string | null }) {
  const boxes = useMailboxes(); const go = useAction((p: string) => connect(p, location.pathname + location.search))
  if (boxes.error) return <ErrorState error={boxes.error} retry={() => boxes.refetch()} />; if (!boxes.data) return <Rows n={3} />
  const { data, available } = boxes.data
  if (data.length) return <Mails about={about} to={to} boxes={data} />
  return <Empty icon={Mail} title={available.length ? 'See your mail with this client here' : 'Email isn’t set up yet'} body={available.length ? 'Connect your mailbox. Your mail stays private: colleagues see only what you add to the history.' : 'An administrator connects Google or Microsoft once for everybody. After that, each person adds their own mailbox.'}
    action={available.length ? <div className="flex flex-wrap justify-center gap-2">{available.map((p) => <Button data-action="mail.emails.connect" key={p} data-item={p} variant="primary" loading={go.isPending && go.variables === p} onClick={() => go.mutate(p)}>Connect {MAIL[p]}</Button>)}</div> : <Link data-action="mail.emails.settings" href="/settings/mailboxes" className={buttonClass({ variant: 'secondary' })}>Email accounts</Link>} />
}
function Mails({ about, to, boxes }: { about: About; to?: string | null; boxes: Row[] }) {
  const key = JSON.stringify(about); const q = useQuery({ queryKey: ['mail', key], staleTime: 60_000, queryFn: () => api.get<Page>(`/mail?${query(about)}`) }); const [more, setMore] = useState<Page[]>([]), [open, setOpen] = useState<string | null>(null), [write, setWrite] = useState<{ answers?: Letter } | null>(null)
  useEffect(() => { setMore([]); setOpen(null) }, [key])
  // Each mailbox has its own next page.
  const next = new Map<string, string>(); for (const p of q.data ? [q.data, ...more] : []) for (const m of p.mailboxes) { if (m.next) next.set(m.id, m.next); else next.delete(m.id) }
  const older = useAction(async () => { const got = await Promise.all([...next].map(([mailbox, page]) => api.get<Page>(`/mail?${query({ ...about, mailbox, page })}`))); setMore((m) => [...m, ...got]) })
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!q.data) return <Rows n={4} />
  const all = together([q.data, ...more].map((p) => p.data)), bad = q.data.mailboxes.filter((m) => m.error)
  return <div className="grid grid-cols-1 gap-3">
    <div className="flex flex-wrap items-center gap-2"><p className="min-w-40 flex-1 text-sm text-ink-2">Only you see these. Add a mail to the history to share it.</p><Button data-action="mail.emails.write" variant="primary" icon={PenLine} onClick={() => setWrite({})}>Write</Button></div>
    {bad.map((m) => <p key={m.id} data-item={m.id} role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm">{m.error} <Link data-action="mail.emails.fix" className="link" href="/settings/mailboxes">Email accounts</Link></p>)}
    {!all.length ? <Empty icon={Mail} title={q.data.addresses.length ? 'No mail with them yet' : 'No address to look for'} body={q.data.addresses.length ? `Looked for ${q.data.addresses.slice(0, 3).join(', ')}${q.data.addresses.length > 3 ? ` and ${q.data.addresses.length - 3} more` : ''}.` : 'Add an email address to the client or its contacts.'} />
      : <ul className="card divide-y divide-line">{all.map((l) => { const k = `${l.mailbox}/${l.id}`; return <One key={k} l={l} about={about} open={open === k} onToggle={() => setOpen(open === k ? null : k)} onAnswer={() => setWrite({ answers: l })} /> })}</ul>}
    {next.size > 0 && <Button data-action="mail.emails.older" className="justify-self-start" loading={older.isPending} onClick={() => older.mutate(undefined)}>Show older</Button>}
    <Write open={!!write} onClose={() => setWrite(null)} boxes={boxes} about={about} to={to ?? q.data.addresses[0]} answers={write?.answers} />
  </div>
}
function One({ l, about, open, onToggle, onAnswer }: { l: Letter; about: About; open: boolean; onToggle: () => void; onAnswer: () => void }) {
  const can = useCan()('crm', true); const q = useQuery({ queryKey: ['letter', l.mailbox, l.id], enabled: open, staleTime: Infinity, queryFn: () => api.get<Letter>(`/mailboxes/${l.mailbox}/mail/${encodeURIComponent(l.id)}`) }); const keep = useAction(() => api.post(`/mailboxes/${l.mailbox}/mail/${encodeURIComponent(l.id)}/keep`, about), ['mail', 'activities']); const kept = !!l.activity_id || keep.isSuccess
  return <li data-item={l.id}><button data-action="mail.emails.open" aria-expanded={open} onClick={onToggle} className="flex w-full items-start gap-3 px-3 py-2.5 text-left hover:bg-hover"><span className="min-w-0 flex-1"><span className="flex items-baseline gap-2"><span className="min-w-0 truncate text-sm font-medium">{l.sent ? `To ${l.to.map(nameOf).join(', ')}` : nameOf(l.from)}</span>{kept && <span className="flex shrink-0 items-center gap-1 text-xs text-ink-2"><Check className="size-3" />In the history</span>}<span className="tnum ml-auto shrink-0 text-xs text-ink-3">{date(l.at, 'd MMM yyyy, HH:mm')}</span></span><span className="block truncate text-sm">{l.subject || 'No subject'}</span>{!open && <span className="block truncate text-sm text-ink-3">{l.snippet}</span>}</span><ChevronDown className={cn('mt-1 size-4 shrink-0 text-ink-3 transition-transform', open && 'rotate-180')} /></button>
    {open && <div className="grid grid-cols-1 gap-3 px-3 pb-3">{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Rows n={2} /> : <><p className="text-xs break-words text-ink-3">{q.data.from.address} to {[...q.data.to, ...q.data.cc].map((p) => p.address).join(', ')}</p><p className="max-h-96 overflow-y-auto text-sm break-words whitespace-pre-wrap">{q.data.text || l.snippet}</p>{!!q.data.attachments.length && <p className="flex items-start gap-1.5 text-sm text-ink-2"><Paperclip className="mt-0.5 size-3.5 shrink-0" />{q.data.attachments.join(', ')} (in your mailbox)</p>}</>}
      <div className="flex flex-wrap gap-2"><Button data-action="mail.emails.answer" size="sm" icon={Reply} onClick={onAnswer}>Answer</Button>{can && !kept && <Button data-action="mail.emails.keep" size="sm" loading={keep.isPending} onClick={() => keep.mutate(undefined)}>Add to history</Button>}</div></div>}</li>
}
