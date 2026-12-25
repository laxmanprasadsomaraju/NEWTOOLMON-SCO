'use client'
import { useQuery } from '@tanstack/react-query'
import { Gauge } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api, ApiError, type Row } from '@/lib/api'
import { useAction, useList } from '@/lib/data'
import { cn, date, money, pct } from '@/lib/format'
import { Button, Checkbox, Dialog, ErrorState, FormField, Input, Select } from '@/components/ui'
import { Rows, Section } from '@/components/business'

type PhaseCap = { id: string; name: string; used_pct: string; cap?: string; used?: string; left?: string }
export type Cap = { capped: boolean; billing: string; then: string; levels: number[]; expenses: boolean; can_change: boolean; can_warn: boolean; currency?: string; cap?: string | null; invoiced?: string; drafts?: string; open?: string; used?: string; left?: string | null; used_pct?: string | null; level?: number | null; pace?: { days: number; per_week: string }; runs_out_on?: string | null; phases: PhaseCap[] }
const THEN = [{ value: 'warn', label: 'Warn, and let somebody allow it' }, { value: 'approval', label: 'Needs an approval' }, { value: 'not_billable', label: 'It isn’t billed' }]
export const useCap = (id: string, enabled = true) => useQuery({ queryKey: ['projects', 'cap', id], enabled, queryFn: () => api.get<Cap>(`/projects/${id}/cap`) })

function Bar({ value, label }: { value: number; label: string }) {
  return <div role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.min(100, Math.round(value))} aria-valuetext={pct(value, 0)} className="h-2 overflow-hidden rounded-full bg-sunken"><div className={cn('h-full rounded-full', value > 100 ? 'bg-danger' : value >= 80 ? 'bg-warn' : 'bg-ink')} style={{ width: `${Math.min(100, Math.max(0, value))}%` }} /></div>
}
/** The most a client agreed to pay for work billed by time: used, left, and when it runs out. */
export function CapSection({ project }: { project: Row }) {
  const timed = project.billing === 'time_materials', q = useCap(project.id, timed), v = q.data, [edit, setEdit] = useState(false); if (!timed) return null
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!v) return <Rows n={2} />; if (!v.capped && !v.can_change) return null
  const m = (x: unknown) => money(x, v.currency), used = Number(v.used_pct ?? 0), whole = v.used_pct !== null && v.used_pct !== undefined
  return <Section title="Agreed maximum" actions={(v.can_change || (v.can_warn && v.capped)) && <Button data-action="projects.cap.change" icon={Gauge} onClick={() => setEdit(true)}>{!v.capped ? 'Set a maximum' : v.can_change ? 'Change' : 'When to warn'}</Button>}>
    {!v.capped ? <p className="text-sm text-ink-3">No maximum. All billable work is invoiced.</p> : <div className="card grid gap-4 p-4 text-sm">
      {whole && <div className="grid gap-2"><p className="flex flex-wrap items-baseline justify-between gap-x-4"><span className="font-semibold">{pct(used, 0)} used</span>{v.cap && <span className="tabular-nums text-ink-2">{m(v.used)} of {m(v.cap)}</span>}</p><Bar value={used} label="Used of the maximum" />
        <p className={cn('text-ink-2', used > 100 && 'text-danger')}>{v.left !== undefined && v.left !== null && (Number(v.left) < 0 ? `${m(-Number(v.left))} over. ` : `${m(v.left)} left. `)}{used >= 100 ? 'It is used up.' : v.runs_out_on ? `At the present pace it runs out on ${date(v.runs_out_on)}.` : 'Nothing was worked lately, so there is no date it runs out.'}</p>
        {v.used !== undefined && <p className="text-xs text-ink-3 tabular-nums">{m(v.invoiced)} invoiced + {m(v.drafts)} on drafts + {m(v.open)} worked and not invoiced{v.pace && Number(v.pace.per_week) > 0 && ` · ${m(v.pace.per_week)} a week in the last ${v.pace.days} days`}</p>}</div>}
      {v.phases.map((p) => <div key={p.id} data-item={p.id} className="grid gap-1.5"><p className="flex flex-wrap justify-between gap-x-4"><span>{p.name}</span><span className="tabular-nums text-ink-2">{p.cap ? `${m(p.used)} of ${m(p.cap)}` : pct(p.used_pct, 0)}</span></p><Bar value={Number(p.used_pct)} label={`Used in ${p.name}`} /></div>)}
      <p className="text-xs text-ink-3">Past it: {THEN.find((t) => t.value === v.then)?.label.replace(/^./, (c) => c.toLowerCase())}.{v.levels.length > 0 && ` Whoever runs the project is told at ${v.levels.map((l) => `${l}%`).join(', ')}.`}{v.expenses && ' Expenses count too.'}</p></div>}
    <CapDialog project={project} v={v} open={edit} close={() => setEdit(false)} /></Section>
}
function CapDialog({ project, v, open, close }: { project: Row; v: Cap; open: boolean; close: () => void }) {
  const phases = useList('project_phases', { filter: { field: 'project_id', op: 'eq', value: project.id }, sort: 'position,start_date', limit: 200 }, open && v.can_change), rows = (phases.data?.data ?? []).filter((p) => !p.is_milestone)
  const [amount, setAmount] = useState(''), [then, setThen] = useState('warn'), [costs, setCosts] = useState(false), [levels, setLevels] = useState(''), [of, setOf] = useState<Record<string, string>>({})
  const go = useAction(() => api.put(`/projects/${project.id}/cap`, { levels: levels.split(/[^0-9]+/).filter(Boolean).map(Number), ...(v.can_change && { amount: amount.trim() || null, then, expenses: costs, phases: Object.entries(of).map(([id, a]) => ({ id, amount: a.trim() || null })) }) }), ['projects', 'project_phases', 'documents', 'reports'], true), err = go.error instanceof ApiError ? go.error : null
  useEffect(() => { if (open) { setAmount(v.cap ?? ''); setThen(v.then ?? 'warn'); setCosts(v.expenses); setLevels((v.levels ?? []).join(', ')); setOf({}); go.reset() } }, [open]) // eslint-disable-line react-hooks/exhaustive-deps
  const submit = () => { if (!go.isPending) go.mutate(undefined, { onSuccess: close }) }, at = (f: string[]) => (f.includes(err?.field ?? '') ? err?.message : undefined)
  return <Dialog data-action="projects.cap.dialog" open={open} onOpenChange={(o) => !o && close()} title="Agreed maximum" description="The most the client pays for work billed by time, before tax." footer={<><Button data-action="projects.cap.cancel" onClick={close}>Cancel</Button><Button data-action="projects.cap.save" variant="primary" loading={go.isPending} onClick={submit}>Save</Button></>}><form className="grid gap-3 sm:grid-cols-2" onSubmit={(e) => { e.preventDefault(); submit() }}>
    {go.error && !at(['amount', 'cap_amount', 'cap_levels']) && <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger sm:col-span-2">{go.error.message}</p>}
    {v.can_change && <><FormField label={`Whole project (${v.currency ?? project.currency ?? 'your currency'})`} hint="Empty: no maximum" error={at(['amount', 'cap_amount'])}>{(p) => <Input data-action="projects.cap.amount" {...p} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />}</FormField><FormField label="What happens past it">{(p) => <Select data-action="projects.cap.then" {...p} value={then} options={THEN} onChange={(x) => x && setThen(x)} />}</FormField></>}
    <FormField label="Warn at (percent)" hint="Several, with commas" error={at(['cap_levels'])}>{(p) => <Input data-action="projects.cap.levels" {...p} value={levels} onChange={(e) => setLevels(e.target.value)} />}</FormField>
    {v.can_change && <label className="flex items-center gap-2 self-end pb-2 text-sm"><Checkbox data-action="projects.cap.expenses" checked={costs} onChange={setCosts} label="Expenses count too" />Expenses count too</label>}
    {rows.length > 0 && <fieldset className="grid gap-2 sm:col-span-2"><legend className="mb-1 text-sm font-medium">Per phase, if agreed</legend>{rows.map((p) => <label key={p.id} data-item={p.id} className="flex items-center gap-3 text-sm"><span className="min-w-0 flex-1 truncate">{p.name}</span><Input data-action="projects.cap.phase-amount" className="w-36" inputMode="decimal" aria-label={`Maximum for ${p.name}`} value={of[p.id] ?? (p.cap_amount === null || p.cap_amount === undefined ? '' : String(p.cap_amount))} onChange={(e) => setOf((s) => ({ ...s, [p.id]: e.target.value }))} /></label>)}</fieldset>}
    <button data-action="projects.cap.submit" type="submit" className="hidden" /></form></Dialog>
}
