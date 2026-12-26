'use client'
import { useQuery } from '@tanstack/react-query'
import { ListChecks, Plus, Trash2 } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import { api, ApiError, type Row } from '@/lib/api'
import { parseNum } from '@/lib/billing'
import { useAction, useList } from '@/lib/data'
import { cn, date, money, pct } from '@/lib/format'
import { Button, Dialog, Empty, ErrorState, IconButton, Input, Pill, Select } from '@/components/ui'
import { Rows, Section } from '@/components/business'

type Doc = { id: string; number: string | null; title: string | null; status: string }
type Part = { id: string; name: string; amount?: string | null; percent?: string | null; phase_id: string | null; phase_name: string | null; due_on: string | null; reached_on: string | null; reached: boolean; state: 'later' | 'ready' | 'drafted' | 'invoiced'; when: string; partly_invoiced: boolean; worth?: string; left?: string; invoiced?: string; documents?: Doc[] }
export type Plan = { billing: string; can_change: boolean; can_mark: boolean; can_invoice: boolean; currency?: string; agreed?: string | null; invoiced?: string; planned?: string; unplanned?: string; parts: Part[] }
export const usePlan = (id: string, enabled = true) => useQuery({ queryKey: ['projects', 'plan', id], enabled, queryFn: () => api.get<Plan>(`/projects/${id}/billing-plan`) })
const STATE = { later: 'Later', ready: 'Ready to invoice', drafted: 'On a draft', invoiced: 'Invoiced' }, TOUCHES = ['projects', 'project_phases', 'documents', 'reports']

/** A fixed price paid in parts: what each is worth, when it is due and whether it was invoiced. */
export function PlanSection({ project }: { project: Row }) {
  const fixed = project.billing === 'fixed', q = usePlan(project.id, fixed), v = q.data, [edit, setEdit] = useState(false), router = useRouter()
  const mark = useAction((p: Part) => api.post(`/billing-parts/${p.id}/reached`, { reached: !p.reached_on }), TOUCHES), bill = useAction((p: Part) => api.post<Row>('/invoices/ready', { project_id: project.id, part_ids: [p.id] }), TOUCHES)
  if (!fixed) return null; if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!v) return <Rows n={3} />; if (!v.parts.length && !v.can_change) return null
  const m = (x: unknown) => money(x, v.currency)
  return <Section title="Billing plan" actions={v.can_change && <Button data-action="projects.plan.change" icon={ListChecks} onClick={() => setEdit(true)}>{v.parts.length ? 'Change plan' : 'Plan the invoices'}</Button>}>
    {!v.parts.length ? <p className="text-sm text-ink-3">No plan yet. Split the price into parts, such as a third at the start, and invoice each when it is reached.</p> : <><ol className="card divide-y divide-line text-sm">{v.parts.map((p) => <li key={p.id} data-item={p.id} className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3"><div className="min-w-40 flex-1"><p className="font-medium">{p.name}</p><p className="text-ink-2">{!p.phase_id && p.due_on ? `on ${date(p.due_on)}` : p.when}{p.partly_invoiced && ' · partly invoiced'}</p></div>
        {p.worth !== undefined && <p className="text-right tabular-nums"><span className="font-medium">{m(p.worth)}</span>{p.percent && <span className="block text-xs text-ink-3">{pct(p.percent)} of the price</span>}</p>}<Pill className={cn(p.state === 'ready' && 'font-medium')}>{STATE[p.state]}</Pill>
        <div className="flex flex-wrap items-center gap-1.5">{p.documents?.map((d) => <Link key={d.id} data-action="projects.plan.document" data-item={d.id} href={`/documents/${d.id}`} className="text-sm underline underline-offset-2">{d.number || d.title || 'Draft invoice'}</Link>)}{v.can_mark && (p.state === 'later' || (p.state === 'ready' && p.reached_on)) && <Button data-action="projects.plan.reached" data-item={p.id} size="sm" loading={mark.isPending && mark.variables?.id === p.id} onClick={() => mark.mutate(p)}>{p.reached_on ? 'Not reached yet' : 'Mark as reached'}</Button>}{v.can_invoice && p.state === 'ready' && <Button data-action="projects.plan.invoice" data-item={p.id} size="sm" variant="primary" loading={bill.isPending && bill.variables?.id === p.id} onClick={() => bill.mutate(p, { onSuccess: (d) => router.push(`/documents/${d.id}`) })}>Draft invoice</Button>}</div></li>)}</ol>
      {v.agreed !== undefined && <p className="mt-2 text-sm text-ink-2 tabular-nums">{m(v.invoiced)} of {m(v.agreed)} invoiced{Number(v.unplanned) !== 0 && ` · ${m(v.unplanned)} not in the plan`}</p>}</>}
    {edit && <PlanDialog project={project} v={v} onClose={() => setEdit(false)} />}</Section>
}
type Draft = { key: string; id?: string; name: string; kind: 'percent' | 'amount'; value: string; when: string; due: string }
let n = 0; const key = () => `p${++n}`
const make = (name: string, percent: number, when = 'hand'): Draft => ({ key: key(), name, kind: 'percent', value: String(percent), when, due: '' })
const PRESETS: { label: string; parts: () => Draft[] }[] = [
  { label: 'Half and half', parts: () => [make('At the start', 50), make('On completion', 50)] }, { label: 'Three thirds', parts: () => [make('At the start', 33.33), make('Halfway', 33.33), make('On completion', 33.34)] },
  { label: '30, 40, 30', parts: () => [make('At the start', 30), make('Halfway', 40), make('On completion', 30)] }]
function PlanDialog({ project, v, onClose }: { project: Row; v: Plan; onClose: () => void }) {
  const phases = (useList('project_phases', { filter: { field: 'project_id', op: 'eq', value: project.id }, sort: 'position,start_date', limit: 200 }).data?.data ?? [])
  const [parts, setParts] = useState<Draft[]>(() => v.parts.map((p) => ({ key: p.id, id: p.id, name: p.name, kind: p.percent ? 'percent' : 'amount', value: String(Number(p.percent ?? p.amount ?? 0)), when: p.phase_id ?? (p.due_on ? 'date' : 'hand'), due: p.due_on ?? '' })))
  const go = useAction(() => api.put(`/projects/${project.id}/billing-plan`, { parts: parts.map((p) => ({ id: p.id, name: p.name.trim(), [p.kind]: String(parseNum(p.value) ?? 0), phase_id: p.when !== 'hand' && p.when !== 'date' ? p.when : null, due_on: p.when === 'date' ? p.due || null : null })) }), TOUCHES, true), err = go.error instanceof ApiError ? go.error : null
  const set = (k: string, x: Partial<Draft>) => setParts((s) => s.map((p) => (p.key === k ? { ...p, ...x } : p))), agreed = Number(v.agreed ?? 0), sum = parts.reduce((s, p) => s + (p.kind === 'percent' ? (agreed * (parseNum(p.value) ?? 0)) / 100 : parseNum(p.value) ?? 0), 0), at = err?.field?.match(/^parts\.(\d+)/)?.[1]
  const byPhase = () => { const whole = phases.reduce((s, p) => s + Number(p.budget_amount ?? 0), 0); setParts(phases.map((p) => ({ key: key(), name: p.name, kind: 'amount', value: String(whole ? Number(p.budget_amount ?? 0) : Math.floor((agreed / phases.length) * 100) / 100), when: p.id, due: '' }))) }
  return <Dialog data-action="projects.plan.dialog" open onOpenChange={(o) => !o && onClose()} title="Billing plan" description={`The agreed price${v.agreed ? ` of ${money(v.agreed, v.currency)}` : ''} in parts, before tax. Deposits already invoiced count for the first parts.`} size="lg" footer={<><span className={cn('mr-auto text-sm tabular-nums', agreed > 0 && sum - agreed > 0.005 ? 'text-danger' : 'text-ink-2')}>{money(sum, v.currency)} planned{agreed > 0 && Math.abs(agreed - sum) > 0.01 && `, ${sum > agreed ? `${money(sum - agreed, v.currency)} too much` : `${money(agreed - sum, v.currency)} left`}`}</span><Button data-action="projects.plan.cancel" onClick={onClose}>Cancel</Button><Button data-action="projects.plan.save" variant="primary" loading={go.isPending} onClick={() => go.mutate(undefined, { onSuccess: onClose })}>Save</Button></>}>
    <div className="grid gap-3">{err && <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger">{at !== undefined && `${parts[Number(at)]?.name || `Part ${Number(at) + 1}`}: `}{err.message}</p>}
      {!v.parts.some((p) => Number(p.invoiced)) && <div className="flex flex-wrap items-center gap-1.5 text-sm"><span className="text-ink-2">Start with</span>{PRESETS.map((x) => <Button data-action="projects.plan.preset" key={x.label} data-item={x.label} size="sm" onClick={() => setParts(x.parts())}>{x.label}</Button>)}{phases.length > 0 && <Button data-action="projects.plan.per-phase" size="sm" onClick={byPhase}>One per phase</Button>}</div>}
      {!parts.length && <Empty title="No parts yet" body="Pick a split above or add a part." />}
      <ol className="grid gap-3">{parts.map((p, i) => <li key={p.key} data-item={p.key} className="grid grid-cols-[minmax(0,1fr)_auto] gap-2 rounded-lg border border-line p-3 sm:grid-cols-[minmax(0,1.4fr)_7rem_4.5rem_minmax(0,1fr)_auto] sm:border-0 sm:p-0"><Input data-action="projects.plan.name" className="max-sm:order-1" aria-label={`Name of part ${i + 1}`} placeholder="Name" value={p.name} onChange={(e) => set(p.key, { name: e.target.value })} />
        <div className="flex gap-2 max-sm:order-3 max-sm:col-span-2 sm:contents"><Input data-action="projects.plan.value" className="text-right" inputMode="decimal" aria-label={`Value of part ${i + 1}`} value={p.value} onChange={(e) => set(p.key, { value: e.target.value })} /><Select data-action="projects.plan.kind" className="max-sm:w-28" aria-label={`Percent or amount, part ${i + 1}`} value={p.kind} options={[{ value: 'percent', label: '%' }, { value: 'amount', label: v.currency ?? 'Amount' }]} onChange={(x) => x && set(p.key, { kind: x as Draft['kind'] })} /></div>
        <div className="flex gap-2 max-sm:order-4 max-sm:col-span-2"><Select data-action="projects.plan.when" className="min-w-0 flex-1" aria-label={`When part ${i + 1} is due`} value={p.when} options={[{ value: 'hand', label: 'When somebody says so' }, { value: 'date', label: 'On a date' }, ...phases.map((x) => ({ value: x.id, label: `${x.name} is done` }))]} onChange={(x) => x && set(p.key, { when: x })} />{p.when === 'date' && <Input data-action="projects.plan.due" className="w-36" type="date" aria-label={`Date of part ${i + 1}`} value={p.due} onChange={(e) => set(p.key, { due: e.target.value })} />}</div>
        <IconButton data-action="projects.plan.remove" className="max-sm:order-2" label={`Remove part ${i + 1}`} icon={Trash2} onClick={() => setParts((s) => s.filter((x) => x.key !== p.key))} /></li>)}</ol>
      <Button data-action="projects.plan.add" className="justify-self-start" icon={Plus} onClick={() => { const left = Math.max(0, 100 - parts.reduce((s, p) => s + (p.kind === 'percent' ? parseNum(p.value) ?? 0 : agreed ? ((parseNum(p.value) ?? 0) / agreed) * 100 : 0), 0)); setParts((s) => [...s, make('', Math.round(left * 100) / 100)]) }}>Add a part</Button></div></Dialog>
}
