'use client'
import { api, type Row } from './api'
import { useAction, useCan, useList, useMe } from './data'
import { useSummary } from './agreements/summary'
import { useRows } from './rows'
import { date, hm, human, money, shortDate } from './format'
export type Approval = { key: string; id: string; kind: 'timesheet' | 'time_off' | 'document' | 'expense' | 'agreement' | 'workflow'; title: string; detail: string; who?: string | null; /** what someone asks, in their words */ message?: string | null; due?: string | null; url: string; at?: string }
type Asking = { id: string; kind: string; number: string | null; title: string | null; company_name: string | null; total: number; currency: string | null; asked_by: string | null; since: string; instead_of: string | null; note: string | null }
type Asked = { id: string; title: string; message: string | null; workflow: string; asked_by: string | null; due_at: string | null; created_at: string; created_by: string | null; object_url?: string; object_title?: string; mine: boolean }
/** Everything waiting for a decision that this person is allowed to make. */
export function useApprovals() {
  const me = useMe().data, can = useCan(), lead = !!me && ['owner', 'admin', 'manager'].includes(me.role), time = lead && can('time', true), fin = lead && can('finance', true), agr = can('agreements'); const eq = (value: string) => ({ field: 'status', op: 'eq' as const, value })
  const sheets = useList('timesheets', { filter: eq('submitted'), limit: 100 }, time), off = useList('time_off', { filter: eq('requested'), limit: 100 }, time), docs = useRows<Asking>(['documents', 'to-approve'], '/approvals', !!me && can('finance')), exp = useList('expenses', { filter: eq('submitted'), limit: 100 }, fin), ag = useSummary(agr), asked = useRows<Asked>(['notifications', 'approvals'], '/workflow-approvals?status=pending', !!me)
  const all = [sheets, off, docs, exp, ag, asked]; const cur = me?.org.base_currency
  const rows: Approval[] = [
    ...(sheets.data?.data ?? []).map((r): Approval => ({ key: `t${r.id}`, id: r.id, kind: 'timesheet', title: `Timesheet, week of ${date(r.week_start)}`, detail: r.minutes ? hm(r.minutes) : r.note ?? '', who: r.user_id, url: `/time?user=${r.user_id}&week=${r.week_start}`, at: r.submitted_at })),
    ...(off.data?.data ?? []).map((r): Approval => ({ key: `o${r.id}`, id: r.id, kind: 'time_off', title: `${human(r.kind)}, ${r.start_date === r.end_date ? shortDate(r.start_date) : `${shortDate(r.start_date)} to ${shortDate(r.end_date)}`}`, detail: r.note ?? '', who: r.user_id, url: '/time-off', at: r.created_at })),
    ...(docs.data ?? []).map((r): Approval => ({ key: `d${r.id}`, id: r.id, kind: 'document', title: `${human(r.kind)} ${r.number || r.title || ''}`.trim(), detail: [r.number && r.title, r.company_name, money(r.total, r.currency ?? cur), r.instead_of && `while ${r.instead_of} is away`].filter(Boolean).join(' · '), message: r.note, who: r.asked_by, url: `/documents/${r.id}`, at: r.since })),
    ...(exp.data?.data ?? []).map((r): Approval => ({ key: `e${r.id}`, id: r.id, kind: 'expense', title: r.name, detail: money(r.amount, r.currency ?? cur), who: r.user_id, url: '/expenses', at: r.date })),
    ...(ag.data?.to_approve ?? []).map((r): Approval => ({ key: `a${r.agreement_id}`, id: r.agreement_id, kind: 'agreement', title: r.title, detail: `Agreement ${r.number ?? ''}`.trim(), url: `/agreements/${r.agreement_id}` })),
    ...(asked.data ?? []).filter((r) => r.mine).map((r): Approval => ({ key: `w${r.id}`, id: r.id, kind: 'workflow', title: r.title, detail: [r.object_title, r.workflow].filter(Boolean).join(' · '), message: r.message, due: r.due_at, who: r.created_by, url: r.object_url ?? `/inbox?tab=approvals&approval=${r.id}`, at: r.created_at })),
  ].sort((a, b) => (a.at ?? '').localeCompare(b.at ?? ''))
  const decide = useAction(({ a, ok, note }: { a: Approval; ok: boolean; note?: string }) => a.kind === 'workflow' ? api.post(`/workflow-approvals/${a.id}/decide`, { decision: ok ? 'approved' : 'declined', note }) : a.kind === 'agreement' ? api.post(`/agreements/${a.id}/${ok ? 'approve' : 'reject'}`, { note }) : a.kind === 'timesheet' ? api.post(`/timesheets/${a.id}/${ok ? 'approve' : 'reject'}`, { note }) : a.kind === 'time_off' ? api.post(`/time-off/${a.id}/${ok ? 'approve' : 'reject'}`, { note }) : a.kind === 'expense' ? api.patch<Row>(`/r/expenses/${a.id}`, { status: ok ? 'approved' : 'rejected' }) : api.post(`/documents/${a.id}/${ok ? 'approve' : 'decline'}`, { note }), ['timesheets', 'time_off', 'documents', 'expenses', 'agreements', 'notifications', 'automations'])
  return { rows, decide, /** has a job deciding things, not just asked now and then */ lead: time || fin, allowed: time || can('finance') || agr || (asked.data?.length ?? 0) > 0, loading: all.some((q) => q.isLoading), error: all.find((q) => q.error)?.error, retry: () => all.forEach((q) => q.error && void q.refetch()) }
}
