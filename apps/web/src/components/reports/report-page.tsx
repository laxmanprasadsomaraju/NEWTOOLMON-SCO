'use client'
import { ChartNoAxesCombined, Download, LayoutDashboard, TriangleAlert } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { useRouter } from 'next/navigation'
import { api, qs, type Row } from '@/lib/api'
import { useAction, useCan, useList, useResource } from '@/lib/data'
import { groupLabel, report, type Report } from '@/lib/reports'
import { Button, Dialog, Empty, ErrorState, FormField, PageFrame, Select, Skeleton } from '@/components/ui'
import { RefPicker } from '@/components/records'
import { Chart, type ChartType } from '@/components/charts'
import { DateRange, Gate, presets, Rows, Section, useBase, useParam } from '@/components/business'
import { useReport } from '@/components/projects/projects-page'
import { label, ReportTable } from './report-table'
import { Targets } from './targets'

const FILTER = { project_id: ['projects', 'Any project'], company_id: ['companies', 'Any client'], user_id: ['users', 'Anyone'] } as const
function AddToDashboard({ r, group, onClose }: { r: Report; group: string; onClose: () => void }) {
  const router = useRouter(); const list = useList('dashboards', { limit: 200, sort: 'name' }); const [id, setId] = useState<string | null>(null); const rows = list.data?.data ?? []
  const go = useAction(async () => { const w = await api.get<{ data: Row[] }>(`/r/widgets${qs({ filter: { field: 'dashboard_id', op: 'eq', value: id }, limit: 500 })}`); const y = Math.max(0, ...w.data.map((x) => Number(x.y ?? 0) + Number(x.h ?? 0))); return api.post('/r/widgets', { dashboard_id: id, type: 'report', title: r.title, settings: { report: { name: r.name, group_by: group } }, x: 0, y, w: 6, h: 4 }) }, ['widgets', 'dashboards'])
  return <Dialog open onOpenChange={(v) => !v && onClose()} title="Add to a dashboard" footer={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!id} loading={go.isPending} onClick={() => go.mutate(undefined, { onSuccess: () => { onClose(); toast.success('Added to the dashboard', { action: { label: 'Open', onClick: () => router.push(`/dashboards/${id}`) } }) } })}>Add report</Button></>}>{list.data && !rows.length ? <p className="text-sm text-ink-2">There are no dashboards yet. Create one first.</p> : <FormField label="Dashboard">{(p) => <Select {...p} value={id} onChange={setId} options={rows.map((d) => ({ value: d.id, label: d.name }))} />}</FormField>}</Dialog>
}
function Body({ r }: { r: Report }) {
  const base = useBase(); const can = useCan(); const first = r.range === 'future' ? presets(true)[1]!.range : presets()[r.group === 'Delivery' ? 0 : 5]!.range; const [from, setFrom] = useParam('from', first.from), [to, setTo] = useParam('to', first.to); const [by, setBy] = useParam('by', r.by[0]); const [project_id, setProject] = useParam('project_id'), [company_id, setCompany] = useParam('company_id'), [user_id, setUser] = useParam('user_id'); const [dash, setDash] = useState(false); const values = { project_id, company_id, user_id }, setters = { project_id: setProject, company_id: setCompany, user_id: setUser }; const [names, setNames] = useState<Record<string, string>>({})
  const params = { ...(r.range !== 'none' && { from, to }), group_by: by, ...Object.fromEntries(r.filters.map((f) => [f, values[f]])) }; const q = useReport(r.name, params), d = q.data; const groups = d?.group_bys ?? r.by; const targets = !!useResource('budget_targets')?.can_write
  const chart = d?.chart?.series?.length && d.rows.length > 0 ? d.chart : null; const fmt = chart ? d!.columns.find((c) => c.key === chart.series[0]!.key)?.format : undefined; const MAX = 24; const shown = chart ? (d!.rows.length > MAX && !['month', 'week', 'date'].includes(by) ? d!.rows.slice(0, MAX) : d!.rows) : []
  return <PageFrame title={r.title} icon={ChartNoAxesCombined} crumbs={[{ label: 'Reports', href: '/reports' }]} actions={<>{can('work', true) && <Button icon={LayoutDashboard} onClick={() => setDash(true)}>Add to dashboard</Button>}<Button icon={Download} onClick={() => window.location.assign(`/api/v1/reports/${r.name}${qs({ ...Object.fromEntries(Object.entries(params).filter(([, v]) => v)), format: 'csv' })}`)}>Download CSV</Button></>}
    toolbar={<>{r.range !== 'none' && <DateRange future={r.range === 'future'} value={{ from, to }} onChange={(x) => { setFrom(x.from); setTo(x.to) }} />}{groups.length > 1 && <Select aria-label="Group by" className="h-7.5 w-40" value={by} onChange={setBy} options={groups.map((g) => ({ value: g, label: g === 'none' ? 'Every line' : `By ${groupLabel(g).toLowerCase()}` }))} />}{r.filters.map((f) => <RefPicker key={f} className="h-7.5 w-40" aria-label={FILTER[f][1]} placeholder={FILTER[f][1]} resource={FILTER[f][0]} value={values[f] || null} label={names[values[f]] ?? (values[f] ? 'Selected' : undefined)} onChange={(id, row) => { if (id && row) setNames((n) => ({ ...n, [id]: String(row.name ?? '') })); setters[f](id) }} />)}</>}>
    <p className="mb-4 text-sm text-ink-2">{r.about}</p>{d?.warnings?.map((w) => <p key={w} className="mb-3 flex items-center gap-2 rounded-md bg-warn-soft px-3 py-2 text-sm"><TriangleAlert className="size-4 shrink-0 text-warn" />{w}.</p>)}
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !d ? <div className="grid gap-5"><Skeleton className="h-72" /><Rows /></div> : !d.rows.length ? <Empty icon={ChartNoAxesCombined} title="Nothing to report here" body={r.name === 'targets' ? 'Add targets below to follow progress towards them.' : 'Try a longer period or remove a filter.'} /> : <div className="grid gap-6">{chart && <div className="card p-4"><Chart title={r.title} type={chart.type as ChartType} format={fmt} height={chart.type === 'hbar' ? Math.max(180, Math.min(560, shown.length * 30 + 50)) : 300} x={chart.x} rows={shown.map((x) => ({ ...x, [chart.x]: label(String(x[chart.x] ?? '–')) }))} series={chart.series} />{shown.length < d.rows.length && <p className="mt-2 text-xs text-ink-3">The first {MAX} of {d.rows.length} are charted. The table has them all.</p>}</div>}<ReportTable key={by} data={d} currency={base} group={by} /></div>}
    {r.name === 'targets' && targets && <Section className="mt-8" title="Your targets"><Targets range={{ from, to }} /></Section>}
    {dash && <AddToDashboard r={r} group={by} onClose={() => setDash(false)} />}</PageFrame>
}
export function ReportPage({ name }: { name: string }) { const r = report(name); return r ? <Gate module={r.needs} title={r.title}><Body key={name} r={r} /></Gate> : <PageFrame title="Report not found" crumbs={[{ label: 'Reports', href: '/reports' }]}><Empty title="There is no report with this name" /></PageFrame> }
