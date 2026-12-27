'use client'
import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import { compactMoney, iso, money, num, pct, shortDate } from '@/lib/format'
import { burn } from '@/lib/project-template'
import { Button, ErrorState } from '@/components/ui'
import { Chart } from '@/components/charts'
import { Rows, Section, Stats, useFinance, useManages } from '@/components/business'
import { FromWork } from '@/components/finance/from-work'
import { ClientOrders } from '@/components/finance/client-orders'
import { PlanSection } from './billing-plan'
import { CapSection } from './cap'
import { Expected } from './expected'
import { BudgetMeter, useReport } from './projects-page'

type Fin = { currency?: string; billing: string; budget: { amount?: number | null; hours: number | null }; actual_hours: number; billable_hours: number; other_hours: number; /** Booked or planned from today on. */ booked_hours: number; /** The budget less what is logged and booked. */ left_hours: number | null; due_date: string | null; days_left: number | null; late_tasks: number | null; progress_pct: number | null; quoted?: number; labor_cost?: number; expenses?: number; bills?: number; cost?: number; invoiced?: number; paid?: number; uninvoiced?: number; revenue?: number; wip?: number; margin?: number; margin_pct?: number | null; budget_used_pct: number | null; phases: Row[]; people: Row[] }
export const useFinancials = (id: string) => useQuery({ queryKey: ['projects', 'financials', id], queryFn: () => api.get<Fin>(`/projects/${id}/financials`) })
export function Headline({ id }: { id: string }) {
  const q = useFinancials(id), f = q.data; if (q.error) return null; const c = f?.currency
  return <Stats loading={!f} items={[{ label: 'Hours', value: f && num(f.actual_hours, 1), note: `${num(f?.billable_hours, 1)} billable, ${num(f?.other_hours, 1)} other` },
    (!f || f.left_hours !== null) ? { label: 'Hours left', value: f && num(f.left_hours, 1), note: `of ${num(f?.budget.hours, 0)}, with ${num(f?.booked_hours, 1)} booked`, tone: Number(f?.left_hours) < 0 ? 'danger' : undefined } : f.booked_hours > 0 && { label: 'Booked ahead', value: num(f.booked_hours, 1) },
    f?.days_left != null && { label: 'Days left', value: f.days_left < 0 ? `${-f.days_left} late` : f.days_left, note: `due ${shortDate(f.due_date)}`, tone: f.days_left < 0 ? 'danger' : f.days_left < 7 ? 'warn' : undefined }, !!f?.late_tasks && { label: 'Late tasks', value: f.late_tasks, tone: 'danger' },
     (!f || f.budget_used_pct !== null) && { label: 'Budget used', value: f && pct(f.budget_used_pct, 0), tone: Number(f?.budget_used_pct) > 100 ? 'danger' : Number(f?.budget_used_pct) >= 80 ? 'warn' : undefined }, (!f || f.progress_pct !== null) && { label: 'Progress', value: f && pct(f.progress_pct, 0) }, f?.revenue !== undefined && { label: 'Revenue', value: compactMoney(f.revenue, c), note: `${compactMoney(f.invoiced, c)} invoiced` }, f?.margin !== undefined && { label: 'Margin', value: f.margin_pct === null ? '–' : pct(f.margin_pct, 0), note: compactMoney(f.margin, c), tone: Number(f.margin) < 0 ? 'danger' : undefined }]} />
}
export function Burn({ project }: { project: Row }) {
  const from = String(project.start_date ?? project.created_at).slice(0, 10), to = iso(new Date()); const q = useReport('time', { group_by: 'week', project_id: project.id, from: from < to ? from : to, to }); const rows = burn((q.data?.rows ?? []) as never, Number(project.budget_hours) || null)
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!q.data) return <Rows n={4} />; if (rows.length < 2) return <p className="py-6 text-center text-sm text-ink-3">The chart appears after two weeks of tracked time.</p>
  return <Chart title="Hours used over time" type="line" format="hours" height={240} x="week" rows={rows.map((r) => ({ ...r, week: shortDate(r.week) }))} series={[{ key: 'hours', label: 'Hours used' }, ...(Number(project.budget_hours) ? [{ key: 'budget', label: 'Budget' }] : [])]} />
}
export function Financials({ project }: { project: Row }) {
  const q = useFinancials(project.id), f = q.data; const fin = useFinance(); const all = useManages() || fin.see; const [bill, setBill] = useState(false); if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!f) return <Rows n={8} />; const c = f.currency, rich = f.revenue !== undefined, m = (v: unknown) => money(v, c); const canBill = fin.edit && project.company_id && project.billing !== 'retainer' && project.billing !== 'non_billable'
  const th = 'h-9 px-3 font-medium', r = `${th} text-right`
  return <div className="grid gap-6">{rich && <><Stats items={[{ label: 'Quoted', value: m(f.quoted) }, { label: 'Revenue earned', value: m(f.revenue) }, { label: 'Invoiced', value: m(f.invoiced), note: `${m(f.paid)} paid` }, { label: 'Earned, not invoiced', value: m(f.wip), tone: Number(f.wip) < 0 ? 'warn' : undefined }, { label: 'Unbilled work', value: m(f.uninvoiced) }]} />
    <div className="grid gap-6 lg:grid-cols-2"><Section title="Profit" actions={canBill && <Button data-action="projects.financials.invoice-from-work" onClick={() => setBill(true)}>Invoice from work</Button>}><dl className="card divide-y divide-line text-sm">{([['Revenue', f.revenue], ['Labour', -Number(f.labor_cost)], ['Expenses', -Number(f.expenses)], ['Supplier bills', -Number(f.bills)]] as const).map(([l, v]) => <div key={l} className="flex justify-between px-3 py-2"><dt className="text-ink-2">{l}</dt><dd>{m(v)}</dd></div>)}<div className="flex justify-between px-3 py-2.5 text-base font-semibold"><dt>Margin</dt><dd className={Number(f.margin) < 0 ? 'text-danger' : ''}>{m(f.margin)}{f.margin_pct !== null && f.margin_pct !== undefined && ` · ${pct(f.margin_pct)}`}</dd></div></dl></Section>
      <Section title="Budget"><div className="card grid gap-4 p-4 text-sm">{f.budget.hours ? <BudgetMeter used={f.actual_hours} budget={f.budget.hours} /> : <p className="text-ink-3">No hours budget set.</p>}{f.budget.amount ? <BudgetMeter unit={c ?? ''} used={f.people.reduce((s, p) => s + Number(p.amount ?? 0), 0)} budget={Number(f.budget.amount)} /> : <p className="text-ink-3">No money budget set.</p>}</div></Section></div></>}
    <CapSection project={project} /><PlanSection project={project} />{fin.see && project.company_id && <ClientOrders project={project} title />}
    <Expected id={project.id} />
    {all && <Section title="Hours used over time"><div className="card p-4"><Burn project={project} /></div></Section>}
    <Section title="By phase">{!f.phases.length ? <p className="text-sm text-ink-3">Add phases under Plan to split the budget.</p> : <div className="card overflow-x-auto"><table className="w-full min-w-[480px] text-sm"><thead><tr className="border-b border-line text-left text-xs text-ink-3"><th className={th}>Phase</th><th className={th}>Hours</th>{rich && <><th className={r}>Value</th><th className={r}>Cost</th></>}</tr></thead><tbody>{f.phases.map((p) => <tr key={p.id} className="h-11 border-b border-line last:border-0"><td className="px-3 font-medium">{p.name}</td><td className="px-3">{Number(p.budget_hours) ? <BudgetMeter used={Number(p.actual_hours)} budget={Number(p.budget_hours)} /> : `${num(p.actual_hours, 1)} h`}</td>{rich && <><td className="px-3 text-right">{m(p.amount)}</td><td className="px-3 text-right">{m(p.cost)}</td></>}</tr>)}</tbody></table></div>}</Section>
    <Section title="By person">{!f.people.length ? <p className="text-sm text-ink-3">Nobody has tracked time here yet.</p> : <div className="card overflow-x-auto"><table className="w-full min-w-[480px] text-sm"><thead><tr className="border-b border-line text-left text-xs text-ink-3"><th className={th}>Person</th><th className={r}>Hours</th><th className={r}>Billable</th>{rich && <><th className={r}>Value</th><th className={r}>Cost</th></>}</tr></thead><tbody>{f.people.map((p) => <tr key={p.user_id} className="h-10 border-b border-line last:border-0"><td className="px-3 font-medium">{p.name}</td><td className="px-3 text-right">{num(p.hours, 1)}</td><td className="px-3 text-right">{num(p.billable_hours, 1)}</td>{rich && <><td className="px-3 text-right">{m(p.amount)}</td><td className="px-3 text-right">{m(p.cost)}</td></>}</tr>)}</tbody></table></div>}</Section>
    <FromWork open={bill} onOpenChange={setBill} project={{ id: project.id, name: project.name }} /></div>
}
