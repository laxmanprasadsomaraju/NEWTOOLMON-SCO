'use client'
import Link from 'next/link'
import { Check, Circle, Trash2, X } from 'lucide-react'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import type { Totals } from '@/lib/billing'
import { useAction } from '@/lib/data'
import { kindInfo, lifecycle } from '@/lib/documents'
import { cn, human, money, num, pct, shortDate } from '@/lib/format'
import { Confirm, IconButton, StatusPill } from '@/components/ui'
import { Section } from '@/components/business'
import { docName } from './document-table'
import type { Full } from './use-document'

export function Progress({ kind, status }: { kind: string; status: string }) {
  const { steps, at } = lifecycle(kind, status); const off = at < 0
  return <ol aria-label="Progress" className="flex flex-wrap items-center gap-y-1 text-sm">{steps.map((s, i) => { const last = i === steps.length - 1, bad = off && last, done = off ? !last : i < at, cur = i === at; return <li key={s} aria-current={cur || bad ? 'step' : undefined} className={cn('flex items-center gap-1.5', cur ? 'font-medium text-ink' : bad ? 'font-medium text-danger' : done ? 'text-ink-2' : 'text-ink-3')}>{i > 0 && <span aria-hidden className="mx-2 h-px w-5 bg-line-strong" />}{bad ? <X className="size-3.5" /> : done || (cur && last) ? <Check className="size-3.5 text-accent" /> : <Circle className={cn('size-2.5', cur && 'fill-accent text-accent')} />}{human(s)}</li> })}</ol>
}
const Line = ({ label, children, strong, className }: { label: React.ReactNode; children: React.ReactNode; strong?: boolean; className?: string }) => <div className={cn('flex justify-between gap-4', strong && 'border-t border-line-strong pt-1.5 text-base font-semibold', className)}><dt className={strong ? '' : 'text-ink-2'}>{label}</dt><dd className="whitespace-nowrap">{children}</dd></div>
export function TotalsBlock({ t, doc, discount }: { t: Totals; doc: Row; discount?: React.ReactNode }) {
  const c = doc.currency; const paid = Number(doc.paid_total ?? 0)
  return <dl className="ml-auto grid w-full max-w-80 gap-1.5 text-sm">{(t.discount !== 0 || discount) && <Line label="Lines">{money(t.gross, c)}</Line>}{(discount || t.discount !== 0) && <div className="flex items-center justify-between gap-4"><dt className="flex items-center gap-2 text-ink-2">Discount {discount ?? pct(doc.discount_pct)}</dt><dd>{t.discount ? `−${money(t.discount, c)}` : money(0, c)}</dd></div>}<Line label="Subtotal">{money(t.subtotal, c)}</Line>{t.taxes.map((x) => <Line key={x.rate} label={`Tax ${pct(x.rate)} on ${money(x.net, c)}`}>{money(x.tax, c)}</Line>)}<Line label="Total" strong>{money(t.total, c)}</Line>{paid !== 0 && <><Line label="Paid">{money(paid, c)}</Line><Line label="Balance" className="font-medium">{money(doc.balance, c)}</Line></>}{t.optional_total !== 0 && <Line label="Optional extras, not included">{money(t.optional_total, c)}</Line>}</dl>
}
export function MarginPanel({ t, currency }: { t: Totals; currency: string }) {
  return <Section title={<>Margin <span className="text-xs font-normal text-ink-3">internal</span></>}><dl className="card grid gap-1.5 p-3 text-sm"><Line label="Subtotal">{money(t.subtotal, currency)}</Line><Line label="Cost">{money(t.cost_total, currency)}</Line><Line label="Margin" strong><span className={cn(t.margin < 0 && 'text-danger')}>{money(t.margin, currency)}{t.margin_pct !== null && ` · ${pct(t.margin_pct)}`}</span></Line>{t.hours > 0 && <><Line label="Hours">{num(t.hours)}</Line><Line label="Average per hour">{money(t.subtotal / t.hours, currency)}</Line></>}</dl></Section>
}
export function Payments({ full, canEdit }: { full: Full; canEdit: boolean }) {
  const [ask, setAsk] = useState<Row | null>(null); const del = useAction((id: string) => api.del(`/r/payments/${id}`), ['payments', 'documents', 'reports']); if (!full.payments.length) return null
  return <Section title="Payments"><ul className="card divide-y divide-line text-sm">{full.payments.map((p) => <li key={p.id} data-item={p.id} className="flex min-h-10 items-center gap-2 px-3 py-1.5"><span className="min-w-0 flex-1"><span className="block font-medium">{money(p.amount, full.document.currency)}</span><span className="block truncate text-xs text-ink-3">{shortDate(p.date)} · {p.credit_note_id ? <Link data-action="finance.doc-side.credit-note" className="hover:underline" href={`/documents/${p.credit_note_id}`}>Credit note {p._labels?.credit_note_id}</Link> : human(p.method)}{p.reference && ` · ${p.reference}`}</span></span>{canEdit && !p.credit_note_id && p.method !== 'credit' && <IconButton data-action="finance.doc-side.delete-payment" label="Delete payment" icon={Trash2} onClick={() => setAsk(p)} />}</li>)}</ul><Confirm data-action="finance.doc-side.delete-this-payment" open={!!ask} onOpenChange={() => setAsk(null)} title="Delete this payment?" body={`${money(ask?.amount, full.document.currency)} becomes outstanding again.`} action="Delete payment" loading={del.isPending} onConfirm={() => del.mutate(ask!.id, { onSuccess: () => setAsk(null) })} /></Section>
}
/** Who has to agree, in which order, and why. Before anybody is asked it says who will be. */
export function Approvals({ full }: { full: Full }) {
  const rows = full.approvals, open = (full.approval?.reasons ?? []).filter((r) => !r.done && !rows.some((a) => a.rule_id === r.rule_id && (a.why === r.text || !a.why))); if (!rows.length && !open.length) return null
  const whys = [...new Set(rows.map((a) => a.why ?? ''))]
  return <Section title="Approvals"><div className="card divide-y divide-line text-sm">{whys.map((w) => { const of = rows.filter((a) => (a.why ?? '') === w), many = new Set(of.map((a) => a.step)).size > 1; return <div key={w} className="py-1.5">{w && <h3 className="px-3 pt-1 text-xs font-medium text-ink-3">{w}</h3>}<ul>{of.map((a) => <li key={a.id} className="px-3 py-1.5"><span className="flex items-center gap-2">{many && <span className="text-xs text-ink-3 tabular-nums">{a.step}.</span>}<span className="min-w-0 flex-1 truncate">{a.approver_name}</span><StatusPill status={a.status} /></span>{a.stand_in_for && <span className="block text-xs text-ink-3">for {a.stand_in_for}</span>}{a.note && <span className="mt-0.5 block text-ink-2">{a.note}</span>}</li>)}</ul></div> })}
    {open.map((r) => <div key={r.rule_id ?? r.text} className="px-3 py-2"><p className="font-medium">{r.text}</p><p className="text-ink-2">Needs {r.steps.map((s) => (s.people.length ? s.people.join(s.need === 'all' ? ' and ' : ' or ') : 'a manager')).join(', then ')}</p></div>)}</div></Section>
}
export function Lineage({ full }: { full: Full }) {
  const all = [...(full.source ? [{ ...full.source, how: 'From' }] : []), ...full.derived.map((d) => ({ ...d, how: 'To' }))]; if (!all.length && !full.project) return null
  return <Section title="Linked"><ul className="card divide-y divide-line text-sm">{full.project && <li><Link data-action="finance.doc-side.project" href={`/projects/${full.project.id}`} className="flex min-h-10 items-center gap-2 px-3 hover:bg-hover"><span className="w-10 text-xs text-ink-3">Project</span><span className="truncate font-medium">{full.project.name}</span></Link></li>}{all.map((d) => <li key={d.id} data-item={d.id}><Link data-action="finance.doc-side.open-documents" href={`/documents/${d.id}`} className="flex min-h-11 items-center gap-2 px-3 py-1.5 hover:bg-hover"><span className="w-10 text-xs text-ink-3">{d.how}</span><span className="min-w-0 flex-1"><span className="block truncate font-medium">{docName(d)}</span><span className="text-xs text-ink-3">{kindInfo(d.kind).one} · {money(d.total, d.currency)}</span></span><StatusPill status={d.status} /></Link></li>)}</ul></Section>
}
