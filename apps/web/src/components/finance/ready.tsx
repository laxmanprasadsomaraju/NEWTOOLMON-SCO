'use client'
import { useQuery } from '@tanstack/react-query'
import { CircleAlert, FileText, HandCoins, ReceiptText } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import { api, qs, type Row } from '@/lib/api'
import { useAction } from '@/lib/data'
import { hm, money, shortDate } from '@/lib/format'
import { Button, Empty, ErrorState, PageFrame, StatusPill } from '@/components/ui'
import { Gate, Rows, Stats } from '@/components/business'
import { FromWork, type WorkTarget } from './from-work'

type Blocked = { reason: string; then?: string; text: string; minutes?: number; count?: number; amount?: string; currency?: string; since?: string; people?: { user_id: string; name: string; minutes: number }[]; url?: string }
export type ReadyRow = { project_id: string; name: string; billing: string; company_name: string | null; manager_name: string | null; currency: string; agreed?: string | null; invoiced?: string | null; can_draft: boolean; why_not: string | null; drafts: Row[]; blocked: Blocked[]
  ready: { any: boolean; minutes: number; hours_amount?: string; expenses: number; expenses_amount?: string; parts: { phase_id: string | null; name: string; amount?: string }[]; amount?: string; from: string | null; to: string | null } }
type Ready = { currency: string; money: boolean; can_draft: boolean; projects: ReadyRow[]; totals: { amount?: string; minutes: number } }
export const useReady = (project?: string, enabled = true) => useQuery({ queryKey: ['documents', 'ready', project], enabled, queryFn: () => api.get<Ready>(`/invoices/ready${qs({ project_id: project })}`) })

const Part = ({ label, value }: { label: string; value?: string }) => <li className="flex min-w-0 items-baseline gap-2"><span className="min-w-0 truncate">{label}</span>{value && <span className="ml-auto shrink-0 tabular-nums">{value}</span>}</li>
function Project({ r, all, onPick }: { r: ReadyRow; all: Ready; onPick: (p: WorkTarget) => void }) {
  const router = useRouter(); const go = useAction((over: string | void) => api.post<Row>('/invoices/ready', { project_id: r.project_id, over_cap: over || undefined }), ['documents', 'time_entries', 'expenses', 'projects', 'reports']); const m = (v?: string) => (all.money ? money(v, r.currency) : undefined)
  const draft = (over?: string) => go.mutate(over, { onSuccess: (d) => router.push(`/documents/${d.id}`) })
  return <li data-item={r.project_id} className="grid gap-x-8 gap-y-3 px-4 py-4 lg:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)_minmax(0,1.4fr)_auto]">
    <div className="min-w-0"><Link data-action="finance.ready.project" href={`/projects/${r.project_id}`} className="block truncate font-medium hover:underline">{r.name}</Link><p className="truncate text-sm text-ink-2">{r.company_name ?? 'No client'}</p>{r.manager_name && <p className="truncate text-xs text-ink-3">Run by {r.manager_name}</p>}{all.money && r.billing === 'fixed' && r.agreed && <p className="text-xs text-ink-3">{money(r.invoiced, r.currency)} of {money(r.agreed, r.currency)} invoiced</p>}</div>
    <div className="min-w-0 text-sm">{r.ready.any ? <><h3 className="mb-1 text-xs font-medium text-ink-3">Ready</h3><ul className="grid gap-0.5">{r.ready.parts.map((p) => <Part key={p.phase_id ?? p.name} label={p.name} value={m(p.amount)} />)}{r.ready.minutes > 0 && <Part label={`${hm(r.ready.minutes)} worked`} value={m(r.ready.hours_amount)} />}{r.ready.expenses > 0 && <Part label={`${r.ready.expenses} ${r.ready.expenses === 1 ? 'expense' : 'expenses'}`} value={m(r.ready.expenses_amount)} />}</ul>{all.money && <p className="mt-1 flex border-t border-line pt-1 font-semibold"><span>Before tax</span><span className="ml-auto tabular-nums">{m(r.ready.amount)}</span></p>}{r.ready.from && <p className="text-xs text-ink-3">{shortDate(r.ready.from)}{r.ready.to !== r.ready.from && ` – ${shortDate(r.ready.to)}`}</p>}</> : <p className="text-ink-3">Nothing ready yet</p>}</div>
    <div className="min-w-0 text-sm">{r.blocked.length > 0 && <><h3 className="mb-1 text-xs font-medium text-ink-3">In the way</h3><ul className="grid gap-1.5">{r.blocked.map((b, i) => <li key={`${b.reason}${i}`} data-item={`${b.reason}${i}`} className="flex min-w-0 items-start gap-2"><CircleAlert aria-hidden className="mt-0.5 size-3.5 shrink-0 text-warn" /><div className="min-w-0">{b.url ? <Link data-action="finance.ready.blocked" href={b.url} className="hover:underline">{b.text}</Link> : b.text}<span className="text-ink-2">{[b.minutes ? hm(b.minutes) : null, b.count ? String(b.count) : null, b.amount ? money(b.amount, b.currency ?? r.currency) : null].filter(Boolean).map((x) => ` · ${x}`)}</span>{b.people && <p className="text-xs text-ink-3">{b.people.map((p) => `${p.name} ${hm(p.minutes)}`).join(', ')}{b.since && `, since ${shortDate(b.since)}`}</p>}{b.reason === 'over_cap' && all.can_draft && b.then !== 'not_billable' && <span className="mt-1 flex flex-wrap gap-1.5"><Button data-action="finance.ready.take-off" size="sm" loading={go.isPending} onClick={() => draft('deduct')}>Bill it and take it off</Button><Button data-action="finance.ready.bill-over" size="sm" loading={go.isPending} onClick={() => draft('bill')}>Bill past the maximum</Button></span>}</div></li>)}</ul></>}
      {r.drafts.length > 0 && <ul className="mt-2 grid gap-1">{r.drafts.map((d) => <li key={d.id} data-item={d.id} className="flex min-w-0 items-center gap-2"><FileText aria-hidden className="size-3.5 shrink-0 text-ink-3" /><Link data-action="finance.ready.draft" href={`/documents/${d.id}`} className="min-w-0 truncate hover:underline">{d.title || 'Draft invoice'}</Link><span className="shrink-0 text-ink-2">{money(d.subtotal, d.currency)}</span><StatusPill status={d.status} /></li>)}</ul>}</div>
    {all.can_draft && <div className="flex items-start gap-1.5 lg:flex-col lg:items-stretch"><Button data-action="finance.ready.make-draft" variant={r.can_draft ? 'primary' : undefined} icon={ReceiptText} disabled={!r.can_draft} title={r.why_not ?? undefined} loading={go.isPending} onClick={() => draft()}>Draft invoice</Button><Button data-action="finance.ready.choose" variant="ghost" onClick={() => onPick({ id: r.project_id, name: r.name })}>Choose the work</Button></div>}
  </li>
}
/** Per project: what can be invoiced, what is in the way, and the draft in one step. */
export function ReadyList() {
  const q = useReady(), v = q.data; const [pick, setPick] = useState<WorkTarget | null>(null)
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!v) return <Rows n={5} />
  if (!v.projects.length) return <Empty icon={HandCoins} title="Nothing to invoice" body={v.money ? 'Approved hours, approved expenses and finished phases show up here until they are on an invoice.' : 'This page is for people who run a project. Yours shows up here as soon as you are its manager.'} />
  const ready = v.projects.filter((r) => r.ready.any); const held = v.projects.filter((r) => r.blocked.length)
  return <><Stats className="mb-4 max-w-xl" items={[v.money && { label: 'Ready, before tax', value: money(v.totals.amount, v.currency) }, { label: 'Approved hours', value: hm(v.totals.minutes) }, { label: 'Projects ready', value: ready.length }, { label: 'Held up', value: held.length, tone: held.length ? 'warn' : undefined }]} /><ul className="card divide-y divide-line">{v.projects.map((r) => <Project key={r.project_id} r={r} all={v} onPick={setPick} />)}</ul><FromWork open={!!pick} project={pick ?? undefined} onOpenChange={() => setPick(null)} /></>
}
export function ReadyPage() { return <Gate module="projects" title="Ready to invoice"><PageFrame title="Ready to invoice" icon={HandCoins}><ReadyList /></PageFrame></Gate> }
