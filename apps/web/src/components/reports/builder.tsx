'use client'
/** One screen for ready-made, saved and new reports: look at it, change it, keep it, send it. */
import { CalendarClock, ChartNoAxesCombined, Download, LayoutDashboard, MoreHorizontal, Pencil, Printer, Save, Trash2 } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api, qs, type Row } from '@/lib/api'
import { download, fileName } from '@/lib/csv'
import { useAction, useCan, useList, useMe, useMember, useMembers, useRemove, useRow, useSave } from '@/lib/data'
import { useFields } from '@/lib/fields'
import { cn } from '@/lib/format'
import { ready, type ReportSettings } from '@/lib/report-library'
import { defaultDate, defaultPerson, missing, WIDGETS, type DashFilters, type Settings, type WidgetType } from '@/lib/widgets'
import { Icon } from '@/components/icon'
import { MultiSelect } from '@/components/filter-builder'
import { useWidgetData } from '@/components/dashboards/data'
import { WidgetForm } from '@/components/dashboards/config'
import { FilterBar } from '@/components/dashboards/filters'
import { exportRows, LiveWidget } from '@/components/dashboards/tile'
import { Avatar, Button, Confirm, Dialog, Empty, ErrorState, FormField, Input, Menu, PageFrame, Select, Skeleton, Switch, Textarea } from '@/components/ui'
import { EVERY } from './reports-page'

type Draft = { name: string; description: string; type: WidgetType; settings: ReportSettings }
const SHOWN: WidgetType[] = ['bar', 'stacked_bar', 'line', 'area', 'pie', 'donut', 'funnel', 'table', 'number', 'list', 'report']
const CRUMBS = [{ label: 'Reports', href: '/reports' }]
/** Changing the kind of picture keeps the question, trimmed or stretched to the groupings the new one needs. */
export function retype(d: Draft, type: WidgetType): Draft {
  const s = d.settings, to = WIDGETS[type], source = s.query?.source ?? s.source, filter = s.query?.filter ?? s.filter
  if (to.shape === WIDGETS[d.type].shape) return { ...d, type, settings: s.query ? { ...s, query: { ...s.query, group_by: (s.query.group_by ?? []).slice(0, to.groups?.[1] ?? 0) } } : s }
  const keep = { filters: s.filters, date_field: s.date_field, person_field: s.person_field }
  return { ...d, type, settings: to.shape === 'measure' ? { ...keep, ...(source && { query: { source, measure: { agg: 'count' }, group_by: [], filter } }) } : to.shape === 'records' ? { ...keep, ...(source && source !== 'tasks' && { source, filter }) } : { filters: s.filters } }
}
export function ReadyReport({ id }: { id: string }) {
  const can = useCan(), me = useMe().data, r = ready(id); if (!me) return null
  if (!r || !can(r.needs)) return <PageFrame title="Report not found" crumbs={CRUMBS}><Empty title={r ? 'You don’t have access to this report' : 'There is no report with this name'} /></PageFrame>
  return <Builder key={id} start={{ name: r.title, description: r.about, type: r.type, settings: r.settings! }} />
}
export const NewReport = () => <Builder start={{ name: '', description: '', type: 'bar', settings: {} }} fresh />
export function SavedReport({ id }: { id: string }) {
  const q = useRow('saved_reports', id); if (q.error) return <PageFrame title="Report not found" crumbs={CRUMBS}><ErrorState error={q.error} retry={() => q.refetch()} /></PageFrame>
  return q.data ? <Builder key={`${id}:${q.data.updated_at}`} row={q.data} start={{ name: q.data.name, description: q.data.description ?? '', type: q.data.type, settings: q.data.settings }} /> : <PageFrame title="Report" crumbs={CRUMBS}><Skeleton className="h-96" /></PageFrame>
}
function Builder({ start, row, fresh }: { start: Draft; row?: Row; fresh?: boolean }) {
  const can = useCan()('work', true), router = useRouter(), [d, setD] = useState(start), [edit, setEdit] = useState(!!fresh), [ask, setAsk] = useState<'save' | 'mail' | 'delete' | 'dash' | null>(null), by = useMember(row?.created_by)
  const s = d.settings, filters = s.filters ?? {}, set = (p: Partial<Settings>) => setD((x) => ({ ...x, settings: { ...x.settings, ...p } })), setFilters = (f: DashFilters) => setD((x) => ({ ...x, settings: { ...x.settings, filters: f } })), draft = { type: d.type, title: d.name || 'New report', settings: s }
  const need = missing(d.type, s), changed = JSON.stringify(d) !== JSON.stringify(start), fields = useFields(s.query?.source ?? s.source), remove = useRemove('saved_reports'), save = useSave('saved_reports'), kind = WIDGETS[d.type], noList = (s.query?.source ?? s.source) === 'tasks'
  // Which date and person the filters go by is written down, so an emailed copy is worked out the same way.
  const full = useMemo(() => ({ ...s, date_field: s.date_field ?? defaultDate(fields), person_field: s.person_field ?? defaultPerson(fields) }), [s, fields])
  const q = useWidgetData(draft, filters, useMemo(() => new Date(), [])), csv = q.data ? exportRows(q.data.data) : null, tabular = kind.shape === 'measure' && !['number', 'table'].includes(d.type) && !!s.query
  const update = () => save.mutate({ id: row!.id, name: d.name.trim() || row!.name, description: d.description, type: d.type, settings: full }, { onSuccess: () => { toast('Report saved'); setEdit(false) } })
  return <PageFrame title={d.name || 'New report'} icon={ChartNoAxesCombined} crumbs={CRUMBS} actions={<>
    {can && !fresh && <Button data-action="reports.builder.done-editing" icon={Pencil} aria-pressed={edit} onClick={() => setEdit(!edit)}>{edit ? 'Done editing' : 'Edit'}</Button>}
    {row && can && <Button data-action="reports.builder.email-it" icon={CalendarClock} onClick={() => setAsk('mail')}>{row.every === 'never' ? 'Email it' : EVERY[row.every]}</Button>}
    {can && row && changed && <Button data-action="reports.builder.save-changes" variant="primary" icon={Save} loading={save.isPending} disabled={!!need} onClick={update}>Save changes</Button>}
    {can && !row && <Button data-action="reports.builder.save-report" variant="primary" icon={Save} disabled={!!need} onClick={() => setAsk('save')}>Save report</Button>}
    <Menu align="end" trigger={<Button data-action="reports.builder.more" size="icon" variant="ghost" icon={MoreHorizontal} aria-label="More" />} items={[csv !== null && { act: 'reports.builder.download-csv', label: 'Download CSV', icon: Download, onSelect: () => download(`${fileName(draft.title)}.csv`, csv, 'text/csv') }, { act: 'reports.builder.print-or-save-as-pdf', label: 'Print or save as PDF', icon: Printer, onSelect: () => window.print() }, can && !need && { act: 'reports.builder.add-to-a-dashboard', label: 'Add to a dashboard', icon: LayoutDashboard, onSelect: () => setAsk('dash') }, can && row && { act: 'reports.builder.save-as-a-new-report', label: 'Save as a new report', icon: Save, onSelect: () => setAsk('save') }, can && row && 'separator', can && row && { act: 'reports.builder.delete', label: 'Delete', icon: Trash2, danger: true, onSelect: () => setAsk('delete') }]} /></>}
    toolbar={!need && <FilterBar value={filters} onChange={setFilters} end={q.skipped.length > 0 && <span className="text-sm text-ink-3">This data can’t be filtered by {q.skipped.join(' or ')}</span>} />}>
    <div className={cn('grid gap-6', edit && 'lg:grid-cols-[minmax(0,1fr)_400px]')}><div className="grid min-w-0 content-start gap-6 print-root">{(d.description || row) && <p className="text-sm text-ink-2">{d.description}{row && by && <span className="text-ink-3">{d.description && ' '}Made by {by.name}.</span>}</p>}
      <section className="card p-4" aria-label={draft.title}><div className={d.type === 'number' ? 'h-36' : d.type === 'list' || d.type === 'table' || d.type === 'report' ? 'h-[62vh]' : 'h-[46vh] min-h-72'}>{need ? <div className="grid h-full place-content-center text-center"><p className="font-medium">{fresh && !s.query && !s.source ? 'What do you want to know?' : need}</p><p className="mt-1 text-sm text-ink-2">Choose the data and how to show it. The report appears here as you go.</p></div> : <LiveWidget widget={draft} filters={filters} />}</div></section>
      {tabular && !need && <section className="card p-4" aria-label="Figures"><h2 className="mb-2 text-base">Figures</h2><div className="max-h-[60vh] overflow-auto"><LiveWidget widget={{ ...draft, type: 'table' }} filters={filters} /></div></section>}</div>
      {edit && <aside aria-label="Edit report" className="card grid content-start gap-5 p-4 lg:sticky lg:top-0 lg:max-h-[calc(100dvh-10rem)] lg:self-start lg:overflow-y-auto">
        <div><p className="mb-1.5 text-sm font-medium text-ink-2">Show as</p><div role="radiogroup" aria-label="Show as" className="grid grid-cols-4 gap-1.5">{SHOWN.filter((t) => !noList || t !== 'list').map((t) => <button data-action="reports.builder.open-label" key={t} data-item={t} type="button" role="radio" aria-checked={d.type === t} onClick={() => setD(retype(d, t))} title={WIDGETS[t].hint} className="flex h-16 flex-col items-center justify-center gap-1 rounded-md border border-line px-1 text-center text-2xs leading-tight text-ink-2 hover:border-line-strong aria-checked:border-accent aria-checked:bg-accent-soft aria-checked:text-accent-ink"><Icon name={WIDGETS[t].icon} className="size-4.5" />{WIDGETS[t].label}</button>)}</div></div>
        <WidgetForm key={kind.shape} type={d.type} s={s} set={set} />
        {row && <><FormField label="Name">{(p) => <Input data-action="reports.builder.name" {...p} value={d.name} onChange={(e) => setD({ ...d, name: e.target.value })} />}</FormField><FormField label="Description">{(p) => <Textarea data-action="reports.builder.description" {...p} rows={2} value={d.description} onChange={(e) => setD({ ...d, description: e.target.value })} />}</FormField></>}</aside>}</div>
    {ask === 'save' && <SaveDialog d={{ ...d, settings: full }} copy={!!row} onClose={() => setAsk(null)} onDone={(id) => router.push(`/reports/saved/${id}`)} />}{ask === 'mail' && row && <MailDialog row={row} onClose={() => setAsk(null)} />}{ask === 'dash' && <DashDialog d={d} onClose={() => setAsk(null)} />}
    <Confirm data-action="reports.builder.delete-this-report" open={ask === 'delete'} onOpenChange={() => setAsk(null)} title="Delete this report?" body={row && row.every !== 'never' ? 'It also stops being emailed. The data it shows is not touched.' : 'The data it shows is not touched.'} action="Delete report" loading={remove.isPending} onConfirm={() => remove.mutate(row!.id, { onSuccess: () => router.push('/reports') })} /></PageFrame>
}
const Share = ({ value, onChange }: { value: boolean; onChange: (v: boolean) => void }) => <div className="flex items-center gap-4"><div className="flex-1"><p className="text-sm font-medium">Share with the team</p><p className="text-sm text-ink-2">Everyone sees it worked out from what they may see themselves</p></div><Switch data-action="reports.builder.share-with-the-team" label="Share with the team" checked={value} onChange={onChange} /></div>
function SaveDialog({ d, copy, onClose, onDone }: { d: Draft; copy: boolean; onClose: () => void; onDone: (id: string) => void }) {
  const [name, setName] = useState(copy ? `${d.name} copy` : d.name), [about, setAbout] = useState(d.description), [team, setTeam] = useState(true), save = useSave('saved_reports'), go = () => name.trim() && save.mutate({ name: name.trim(), description: about.trim() || null, type: d.type, settings: d.settings, visibility: team ? 'main' : 'private' }, { onSuccess: (r) => onDone(r.id) })
  return <Dialog data-action="reports.builder.save-dialog.save-report" open onOpenChange={onClose} title="Save report" footer={<><Button data-action="reports.builder.cancel" onClick={onClose}>Cancel</Button><Button data-action="reports.builder.save-dialog.save-report-2" variant="primary" disabled={!name.trim()} loading={save.isPending} onClick={go}>Save report</Button></>}><form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); go() }}><FormField label="Name">{(p) => <Input data-action="reports.builder.save-dialog.name" {...p} autoFocus value={name} onChange={(e) => setName(e.target.value)} />}</FormField><FormField label="Description">{(p) => <Textarea data-action="reports.builder.save-dialog.description" {...p} rows={2} value={about} onChange={(e) => setAbout(e.target.value)} />}</FormField><Share value={team} onChange={setTeam} /></form></Dialog>
}
function MailDialog({ row, onClose }: { row: Row; onClose: () => void }) {
  const me = useMe().data!.user.id, members = (useMembers().data ?? []).filter((m) => m.active && m.role !== 'guest'), [every, setEvery] = useState<string>(row.every === 'never' ? 'week' : row.every), [to, setTo] = useState<string[]>(row.recipients?.length ? row.recipients : [me]), [team, setTeam] = useState(row.visibility === 'main'), save = useSave('saved_reports'), test = useAction(() => api.post(`/saved_reports/${row.id}/send`)), others = to.some((x) => x !== row.created_by)
  const put = (b: object, done: string) => save.mutate({ id: row.id, ...b }, { onSuccess: () => { toast(done); onClose() } })
  return <Dialog data-action="reports.builder.email-this-report" open onOpenChange={onClose} title="Email this report" footer={<>{row.every !== 'never' && <Button data-action="reports.builder.stop-emailing" className="mr-auto" onClick={() => put({ every: 'never' }, 'It is no longer emailed')}>Stop emailing</Button>}<Button data-action="reports.builder.send-me-one-now" loading={test.isPending} onClick={() => test.mutate(undefined, { onSuccess: () => { toast('A copy is on its way to you') } })}>Send me one now</Button><Button data-action="reports.builder.save-schedule" variant="primary" loading={save.isPending} disabled={!to.length || (others && !team)} onClick={() => put({ every, recipients: to, visibility: team ? 'main' : 'private' }, `It goes out ${EVERY[every]!.toLowerCase()}`)}>Save schedule</Button></>}>
    <div className="grid gap-4"><FormField label="How often" hint={every === 'day' ? 'Early each morning' : every === 'week' ? 'On the first day of the week' : 'On the first of the month'}>{(p) => <Select data-action="reports.builder.how-often" {...p} value={every} options={Object.entries(EVERY).map(([value, label]) => ({ value, label }))} onChange={(v) => v && setEvery(v)} />}</FormField><FormField label="Who gets it" hint="Each person gets the figures they may see. Someone without access gets nothing.">{(p) => <MultiSelect data-action="reports.builder.who-gets-it" id={p.id} label="Who gets it" placeholder="Choose people" value={to} onChange={setTo} options={members.map((m) => ({ value: m.user_id, label: m.name, icon: <Avatar name={m.name} src={m.avatar_url} color={m.color} size={20} /> }))} />}</FormField><Share value={team} onChange={setTeam} />{others && !team && <p role="alert" className="text-sm text-danger">Share it with the team first, or send it only to yourself.</p>}</div></Dialog>
}
function DashDialog({ d, onClose }: { d: Draft; onClose: () => void }) {
  const router = useRouter(), rows = useList('dashboards', { limit: 200, sort: 'name' }).data?.data, [id, setId] = useState<string | null>(null), def = WIDGETS[d.type]
  const go = useAction(async () => { const w = await api.get<{ data: Row[] }>(`/r/widgets${qs({ filter: { field: 'dashboard_id', op: 'eq', value: id }, limit: 500 })}`), y = Math.max(0, ...w.data.map((x) => Number(x.y ?? 0) + Number(x.h ?? 0))), { filters: _, ...settings } = d.settings; return api.post('/r/widgets', { dashboard_id: id, type: d.type, title: d.name, settings, x: 0, y, w: def.w, h: def.h }) }, ['widgets', 'dashboards'])
  return <Dialog data-action="reports.builder.dash-dialog.add-to-a-dashboard" open onOpenChange={onClose} title="Add to a dashboard" footer={<><Button data-action="reports.builder.dash-dialog.cancel" onClick={onClose}>Cancel</Button><Button data-action="reports.builder.add-report" variant="primary" disabled={!id} loading={go.isPending} onClick={() => go.mutate(undefined, { onSuccess: () => { onClose(); toast.success('Added to the dashboard', { action: { label: 'Open', onClick: () => router.push(`/dashboards/${id}`) } }) } })}>Add report</Button></>}>{rows && !rows.length ? <p className="text-sm text-ink-2">There are no dashboards yet. Create one under Dashboards first.</p> : <FormField label="Dashboard" hint="It follows the dashboard’s own period and people">{(p) => <Select data-action="reports.builder.dashboard" {...p} value={id} placeholder="Choose a dashboard" options={(rows ?? []).map((r) => ({ value: r.id, label: r.name }))} onChange={setId} />}</FormField>}</Dialog>
}
