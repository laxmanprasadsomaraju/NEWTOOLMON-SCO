'use client'
import { useQuery } from '@tanstack/react-query'
import { BellRing, MessageSquarePlus, Send, Wallet } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import { useAction } from '@/lib/data'
import { kindInfo } from '@/lib/documents'
import { ago, cn, money, shortDate } from '@/lib/format'
import { Button, Dialog, Empty, ErrorState, FormField, Input, PageFrame, Pill, StatusPill, Textarea } from '@/components/ui'
import { Gate, Rows, Section, Stats } from '@/components/business'
import { SendDialog } from './doc-dialogs'
import { useFull } from './use-document'

type Chase = { today: string; currency: string; can_edit: boolean; ages: { key: string; count: number; amount: string }[]; totals: Record<'to_send' | 'late' | 'not_due' | 'promised', string>; send: Row[]; late: Row[]; not_due: Row[] }
export const useChase = (enabled = true) => useQuery({ queryKey: ['documents', 'chase'], enabled, queryFn: () => api.get<Chase>('/invoices/chase') })
const AGE: Record<string, string> = { '1-30': '1–30 days late', '31-60': '31–60 days late', '61-90': '61–90 days late', 'over-90': 'Over 90 days late' }

/** The mail is only prepared here; it goes out when somebody presses Send in the dialog. */
function Mail({ id, remind, onClose }: { id: string; remind: boolean; onClose: () => void }) { const q = useFull(id); return q.data ? <SendDialog full={q.data} remind={remind} onClose={onClose} /> : <Dialog data-action="finance.chase.loading" open onOpenChange={onClose} title={remind ? 'Send a reminder' : 'Send'}>{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : <Rows n={4} />}</Dialog> }
function Note({ row, onClose }: { row: Row; onClose: () => void }) {
  const [text, setText] = useState(''), [on, setOn] = useState<string>(row.promised_on ?? ''); const moved = on !== (row.promised_on ?? '')
  const save = useAction(async () => { if (moved) await api.patch(`/r/documents/${row.id}`, { promised_on: on || null }); if (text.trim()) await api.post('/updates', { object_type: 'document', object_id: row.id, body_text: text.trim() }) }, ['documents', 'updates'])
  return <Dialog data-action="finance.chase.note-dialog" open onOpenChange={onClose} title={`Note on ${row.number}`} description={row.company_name} footer={<><Button data-action="finance.chase.note-cancel" onClick={onClose}>Cancel</Button><Button data-action="finance.chase.note-save" variant="primary" disabled={!moved && !text.trim()} loading={save.isPending} onClick={() => save.mutate(undefined, { onSuccess: onClose })}>Save</Button></>}>
    <div className="grid gap-3"><FormField label="They promised to pay on" hint="The invoice is marked when that day passes without the money.">{(p) => <Input data-action="finance.chase.promised" {...p} type="date" value={on} onChange={(e) => setOn(e.target.value)} />}</FormField><FormField label="What was said" hint="It is kept with the invoice’s comments. The client never sees it.">{(p) => <Textarea data-action="finance.chase.note" {...p} rows={3} value={text} onChange={(e) => setText(e.target.value)} />}</FormField></div></Dialog>
}
function Item({ r, edit, act }: { r: Row; edit: boolean; act: (k: 'send' | 'remind' | 'note', r: Row) => void }) {
  const facts = r.draft ? [kindInfo(r.kind).one, r.email ? null : 'no email address'] : [r.email ?? 'no email address', r.last_reminded_at ? `reminded ${ago(r.last_reminded_at)}` : r.late ? 'not reminded yet' : null]
  return <li data-item={r.id} className="flex flex-wrap items-start gap-x-4 gap-y-2 px-4 py-3 text-sm">
    <div className="min-w-0 flex-1 basis-60"><Link data-action="finance.chase.open" href={`/documents/${r.id}`} className="font-medium hover:underline">{r.company_name ?? 'No client'}</Link><span className="text-ink-2"> · {r.number ?? (r.title || 'Draft')}</span><p className="truncate text-xs text-ink-3">{facts.filter(Boolean).join(' · ')}</p>{r.note && <p className="mt-1 line-clamp-2 text-ink-2">{r.note.text}<span className="text-xs text-ink-3"> · {r.note.by ? `${r.note.by}, ` : ''}{ago(r.note.at)}</span></p>}</div>
    <div className="w-40 text-xs">{r.draft ? <>{r.status !== 'draft' && <StatusPill status={r.status} />}{r.why_not && <p className="text-warn">{r.why_not}</p>}</> : <><p className={cn(r.late ? 'font-medium text-danger' : 'text-ink-2')}>{r.late ? `${r.days_late} ${r.days_late === 1 ? 'day' : 'days'} late` : r.due_date ? `Due ${shortDate(r.due_date)}` : 'No due date'}</p>{r.promised_on && <p className={r.promise === 'broken' ? 'text-danger' : 'text-ink-2'}>{r.promise === 'broken' ? 'Promised for ' : 'Promised by '}{shortDate(r.promised_on)}</p>}</>}</div>
    <span className="w-28 text-right font-medium tabular-nums">{money(r.draft ? r.total : r.balance, r.currency)}</span>
    {edit && <span className="flex w-52 justify-end gap-1.5">{r.draft ? <Button data-action="finance.chase.send" size="sm" icon={Send} disabled={!!r.why_not} onClick={() => act('send', r)}>Send</Button> : <><Button data-action="finance.chase.write-note" size="sm" variant="ghost" icon={MessageSquarePlus} onClick={() => act('note', r)}>Note</Button><Button data-action="finance.chase.remind" size="sm" icon={BellRing} onClick={() => act('remind', r)}>Remind</Button></>}</span>}
  </li>
}
export function ChaseList() {
  const q = useChase(), v = q.data; const [age, setAge] = useState<string | null>(null), [open, setOpen] = useState<{ kind: 'send' | 'remind' | 'note'; row: Row } | null>(null), [soon, setSoon] = useState(false)
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!v) return <Rows n={5} />
  const act = (kind: 'send' | 'remind' | 'note', row: Row) => setOpen({ kind, row }), late = v.late.filter((r) => !age || r.age === age), list = (rows: Row[]) => <ul className="card divide-y divide-line">{rows.map((r) => <Item key={r.id} r={r} edit={v.can_edit} act={act} />)}</ul>
  if (!v.send.length && !v.late.length && !v.not_due.length) return <Empty icon={Wallet} title="Nothing to send or to chase" body="Drafts that wait to go out and invoices past their due date show up here." />
  return <div className="grid gap-6"><Stats items={[{ label: 'To send', value: money(v.totals.to_send, v.currency) }, { label: 'Late', value: money(v.totals.late, v.currency), tone: Number(v.totals.late) > 0 ? 'danger' : undefined }, { label: 'Promised', value: money(v.totals.promised, v.currency) }, { label: 'Not due yet', value: money(v.totals.not_due, v.currency) }]} />
    <Section title="To send">{v.send.length ? list(v.send) : <p className="text-sm text-ink-3">Every draft has gone out.</p>}</Section>
    <Section title="To chase">{v.late.length ? <><div className="mb-3 flex flex-wrap gap-1.5" role="group" aria-label="How late">{v.ages.filter((a) => a.count > 0).map((a) => <Button key={a.key} data-action="finance.chase.age" data-value={a.key} data-item={a.key} size="sm" aria-pressed={age === a.key} variant={age === a.key ? 'primary' : undefined} onClick={() => setAge(age === a.key ? null : a.key)}>{AGE[a.key]}<span className="tabular-nums opacity-80">{money(a.amount, v.currency)}</span></Button>)}</div>{list(late)}</> : <p className="text-sm text-ink-3">No invoice is past its due date.</p>}</Section>
    {v.not_due.length > 0 && <div><Button data-action="finance.chase.not-due" variant="ghost" size="sm" aria-expanded={soon} onClick={() => setSoon(!soon)}>Not due yet <Pill>{v.not_due.length}</Pill></Button>{soon && <div className="mt-2">{list(v.not_due)}</div>}</div>}
    {open?.kind === 'note' ? <Note row={open.row} onClose={() => setOpen(null)} /> : open && <Mail id={open.row.id} remind={open.kind === 'remind'} onClose={() => setOpen(null)} />}</div>
}
export function ChasePage() { return <Gate module="finance" title="To send and to chase"><PageFrame title="To send and to chase" icon={BellRing}><ChaseList /></PageFrame></Gate> }
