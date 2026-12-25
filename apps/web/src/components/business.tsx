'use client'
/** Parts shared by the CRM, project and finance screens. */
import { usePlace } from '@/lib/panes'
import { useQuery } from '@tanstack/react-query'
import { Download, Lock, Paperclip, Trash2, Upload } from 'lucide-react'
import { endOfMonth, endOfQuarter, endOfYear, startOfMonth, startOfQuarter, startOfYear, subMonths, subQuarters, subYears } from 'date-fns'
import Link from 'next/link'
import { usePathname, useRouter, useSearchParams } from 'next/navigation'
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { api, qs, type Row } from '@/lib/api'
import { useAction, useCan, useMe, useSchema, type Module } from '@/lib/data'
import { ago, cn, human, iso, shortDate } from '@/lib/format'
import { listOf, urlFor } from '@/lib/links'
import { Button, Confirm, Empty, ErrorState, IconButton, Input, Menu, PageFrame, Skeleton } from '@/components/ui'
import { Icon } from '@/components/icon'
import { MediaViewer } from '@/components/media'

/** One value kept in the URL, so tabs, filters and open drawers survive reload and can be shared. */
export function useParam(key: string, fallback = ''): [string, (v: string | null) => void] {
  const sp = useSearchParams(); const path = usePathname(); const router = useRouter(), place = usePlace()
  return [sp.get(key) ?? fallback, (v) => { const n = new URL(place.href()).searchParams; if (!v || v === fallback) n.delete(key); else n.set(key, v); router.replace(`${path}${n.size ? `?${n}` : ''}`, { scroll: false }) }]
}
/** The id of a merged record leads to the one that was kept; the address should say so too. */
export function useFollow(id: string | null | undefined, row: { id: string } | undefined, go: (id: string) => void) { useEffect(() => { if (id && row && row.id !== id) go(row.id) }, [id, row?.id]) } // eslint-disable-line react-hooks/exhaustive-deps
export function useBase() { return useMe().data?.org.base_currency ?? 'USD' }
/** Cost, margin and rates are for people with finance access only. */
export function useFinance() { const can = useCan(); return { see: can('finance'), edit: can('finance', true) } }
export function useManages() { return ['owner', 'admin', 'manager'].includes(useMe().data?.role ?? '') }
export const useOnFiles = (type: string, id: string) => useQuery({ queryKey: ['files', type, id], queryFn: () => api.get<Row[] | { data: Row[] }>(`/files${qs({ object_type: type, object_id: id })}`).then(listOf) })

export function Section({ title, actions, children, className, id }: { title: ReactNode; actions?: ReactNode; children: ReactNode; className?: string; id?: string }) {
  return <section id={id} className={cn('min-w-0', className)}><div className="mb-2 flex min-h-7.5 items-center gap-2"><h2 className="min-w-0 flex-1 truncate text-base">{title}</h2>{actions}</div>{children}</section>
}
export type StatItem = { label: string; value: ReactNode; note?: ReactNode; tone?: 'danger' | 'ok' | 'warn' }
/** Figures in one ruled strip. */
export function Stats({ items, loading, className }: { items: (StatItem | false | null | undefined)[]; loading?: boolean; className?: string }) {
  const shown = items.filter((x): x is StatItem => !!x)
  return <dl className={cn('card grid grid-cols-2 gap-px overflow-hidden bg-line sm:grid-cols-[repeat(auto-fit,minmax(130px,1fr))]', className)}>{shown.map((s, i) => <div key={s.label} className={cn('min-w-0 bg-surface px-3.5 py-2.5', shown.length % 2 === 1 && i === shown.length - 1 && 'max-sm:col-span-2')}><dt className="truncate text-xs text-ink-2">{s.label}</dt><dd className={cn('mt-0.5 truncate text-lg font-semibold', s.tone === 'danger' && 'text-danger', s.tone === 'ok' && 'text-ok', s.tone === 'warn' && 'text-warn')}>{loading ? <Skeleton className="h-6 w-20" /> : s.value}</dd>{s.note && !loading && <dd className="truncate text-xs text-ink-3">{s.note}</dd>}</div>)}</dl>
}
export const Rows = ({ n = 5 }: { n?: number }) => <div className="grid gap-1.5" role="status" aria-label="Loading">{Array.from({ length: n }, (_, i) => <Skeleton key={i} className="h-9" />)}</div>

export type Range = { from: string; to: string }
export function presets(future = false, now = new Date()): { label: string; range: Range }[] {
  const r = (a: Date, b: Date) => ({ from: iso(a), to: iso(b) }); const pm = subMonths(now, 1), pq = subQuarters(now, 1), py = subYears(now, 1)
  if (future) return [{ label: 'Next 3 months', range: r(startOfMonth(now), endOfMonth(subMonths(now, -2))) }, { label: 'Next 6 months', range: r(startOfMonth(now), endOfMonth(subMonths(now, -5))) }, { label: 'Next 12 months', range: r(startOfMonth(now), endOfMonth(subMonths(now, -11))) }, { label: 'This year', range: r(startOfYear(now), endOfYear(now)) }]
  return [{ label: 'This month', range: r(startOfMonth(now), endOfMonth(now)) }, { label: 'Last month', range: r(startOfMonth(pm), endOfMonth(pm)) }, { label: 'This quarter', range: r(startOfQuarter(now), endOfQuarter(now)) }, { label: 'Last quarter', range: r(startOfQuarter(pq), endOfQuarter(pq)) }, { label: 'Last 12 months', range: r(startOfMonth(subMonths(now, 11)), endOfMonth(now)) }, { label: 'This year', range: r(startOfYear(now), endOfYear(now)) }, { label: 'Last year', range: r(startOfYear(py), endOfYear(py)) }]
}
export function DateRange({ value, onChange, future }: { value: Range; onChange: (r: Range) => void; future?: boolean }) {
  const list = presets(future); const cur = list.find((p) => p.range.from === value.from && p.range.to === value.to)
  return <div className="flex flex-wrap items-center gap-1.5"><Menu trigger={<Button data-action="business.custom-range">{cur?.label ?? 'Custom range'}</Button>} items={list.map((p) => ({ act: 'business.option', label: p.label, checked: p === cur, onSelect: () => onChange(p.range) }))} /><Input data-action="business.from" type="date" aria-label="From" className="h-7.5 w-34" value={value.from} max={value.to} onChange={(e) => e.target.value && onChange({ ...value, from: e.target.value })} /><span className="text-ink-3">–</span><Input data-action="business.to" type="date" aria-label="To" className="h-7.5 w-34" value={value.to} min={value.from} onChange={(e) => e.target.value && onChange({ ...value, to: e.target.value })} /></div>
}
const size = (b: number) => (b > 1e6 ? `${(b / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(b / 1e3))} KB`)
export function upload(file: File, object_type?: string, object_id?: string) { const f = new FormData(); if (object_type) f.set('object_type', object_type); if (object_id) f.set('object_id', object_id); f.set('file', file); return api.post<Row & { file?: Row }>('/files', f).then((r) => r.file ?? r) }
export function FilesPanel({ type, id, canWrite = true }: { type: string; id: string; canWrite?: boolean }) {
  const list = useOnFiles(type, id); const input = useRef<HTMLInputElement>(null); const [over, setOver] = useState(false); const [ask, setAsk] = useState<Row | null>(null), [at, setAt] = useState<number | null>(null)
  const add = useAction(async (fs: File[]) => { for (const f of fs) await upload(f, type, id) }, ['files']); const del = useAction((f: string) => api.del(`/files/${f}`), ['files']); const rows = list.data ?? []
  const pick = canWrite && <Button data-action="business.upload-files" icon={Upload} loading={add.isPending} onClick={() => input.current?.click()}>Upload files</Button>
  return <div onDragOver={(e) => { if (canWrite) { e.preventDefault(); setOver(true) } }} onDragLeave={() => setOver(false)} onDrop={(e) => { e.preventDefault(); setOver(false); if (canWrite && e.dataTransfer.files.length) add.mutate([...e.dataTransfer.files]) }} className={cn('rounded-lg', over && 'outline-2 outline-dashed outline-accent')}>
    <input data-action="business.choose-files" ref={input} type="file" multiple hidden aria-label="Choose files" onChange={(e) => { if (e.target.files?.length) add.mutate([...e.target.files]); e.target.value = '' }} />
    {list.isPending ? <Rows n={3} /> : list.error ? <ErrorState error={list.error} retry={() => list.refetch()} /> : !rows.length ? <Empty icon={Paperclip} title="No files yet" body={canWrite ? 'Drop files here or choose them.' : undefined} action={pick} /> : <><div className="mb-2 flex justify-end">{pick}</div><ul className="card divide-y divide-line">{rows.map((f, i) => <li key={f.id} data-item={f.id} className="flex h-11 items-center gap-2.5 px-3 text-sm"><Paperclip className="size-4 shrink-0 text-ink-3" /><button data-action="business.open-name" type="button" onClick={() => setAt(i)} className="min-w-0 truncate text-left font-medium hover:underline">{f.name}</button><span className="ml-auto shrink-0 text-xs text-ink-3">{size(Number(f.size ?? 0))} · {shortDate(f.created_at)}</span><IconButton data-action="business.download" label={`Download ${f.name}`} icon={Download} onClick={() => window.location.assign(`/api/v1/files/${f.id}/content?download=true`)} />{canWrite && <IconButton data-action="business.delete" label={`Delete ${f.name}`} icon={Trash2} onClick={() => setAsk(f)} />}</li>)}</ul></>}
    {at !== null && <MediaViewer files={rows.map((f) => ({ id: f.id, name: f.name, mime: f.mime ?? '', size: f.size, url: `/api/v1/files/${f.id}/content` }))} at={at} onAt={setAt} onClose={() => setAt(null)} />}
    <Confirm data-action="business.delete-this-file" open={!!ask} onOpenChange={() => setAsk(null)} title="Delete this file?" body={ask?.name} action="Delete file" loading={del.isPending} onConfirm={() => del.mutate(ask!.id, { onSuccess: () => setAsk(null) })} /></div>
}
/** Events that don't read as “<verb> this”. */
const DID: Record<string, string> = { client_message: 'wrote in the client conversation', lines_changed: 'changed the lines', timer_stopped: 'stopped a timer', commented: 'wrote an update', merged: 'merged another record into this', unmerged: 'undid a merge into this' }
export function EventFeed({ type, id }: { type: string; id: string }) {
  const q = useQuery({ queryKey: ['events', type, id], queryFn: () => api.get<Row[] | { data: Row[] }>(`/events${qs({ object_type: type, object_id: id, limit: 50 })}`).then(listOf) })
  if (q.isPending) return <Rows n={4} />; if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!q.data.length) return <Empty title="No activity yet" />
  return <ol className="grid gap-2.5 text-sm">{q.data.map((e) => { const fields = Object.keys((e.data?.changes as object) ?? {}).filter((k) => k !== 'updated_at' && k !== '_labels'); return <li key={e.id} className="flex gap-2"><span className="min-w-0 flex-1"><b className="font-medium">{e.actor_name ?? 'Keystead'}</b> <span className="text-ink-2">{e.verb === 'updated' && fields.length ? `changed ${fields.slice(0, 3).map((f) => human(f).toLowerCase()).join(', ')}${fields.length > 3 ? ` and ${fields.length - 3} more` : ''}` : DID[String(e.verb)] ?? `${human(String(e.verb)).toLowerCase()} this`}</span></span><time className="shrink-0 text-xs text-ink-3" dateTime={e.created_at}>{ago(e.created_at)}</time></li> })}</ol>
}
type Graph = { nodes: { id: string; type: string; title: string }[]; edges: { from: string; to: string; key: string; name: string }[] }
/** Everything connected to a record, by the relation that connects it. */
export function Connections({ type, id }: { type: string; id: string }) {
  const q = useQuery({ queryKey: ['links', 'graph', type, id], queryFn: () => api.get<Graph>(`/graph/${type}/${id}?depth=1`) }); const schema = useSchema()
  if (q.isPending) return <Rows n={4} />; if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />
  const nodes = new Map(q.data.nodes.map((n) => [n.id, n])); const groups = new Map<string, Graph['nodes']>()
  for (const e of q.data.edges) { const n = nodes.get(e.from === id ? e.to : e.from); if (!n || n.id === id) continue; const g = groups.get(e.name) ?? []; if (!g.includes(n)) g.push(n); groups.set(e.name, g) }
  if (!groups.size) return <Empty title="No connections yet" body="Deals, projects, documents and people linked to this record appear here." />
  return <div className="grid gap-4">{[...groups].map(([name, list]) => <div key={name}><h3 className="mb-1 text-sm text-ink-2">{human(name)} <span className="font-normal text-ink-3">{list.length}</span></h3><ul className="flex flex-wrap gap-1.5">{list.slice(0, 40).map((n) => { const u = urlFor(n.type, n.id); const inner = <><Icon name={schema.data?.resources.find((r) => r.singular === n.type)?.icon ?? 'square'} className="size-3.5 shrink-0 text-ink-3" /><span className="truncate">{n.title || human(n.type)}</span></>; const cls = 'flex h-7.5 max-w-64 items-center gap-1.5 rounded-md border border-line bg-surface px-2 text-sm'; return <li key={n.id} data-item={n.id}>{u ? <Link data-action="business.link" href={u} className={cn(cls, 'hover:bg-hover')}>{inner}</Link> : <span className={cls}>{inner}</span>}</li> })}{list.length > 40 && <li className="self-center text-sm text-ink-3">and {list.length - 40} more</li>}</ul></div>)}</div>
}
export type Agg = { columns: { key: string }[]; rows: (Row | unknown[])[] }
/** One grouped figure from the query engine, as [group, value] pairs. */
export function useAgg(source: string, field: string, group: string, filter?: object, enabled = true) {
  return useQuery({ queryKey: [source, 'agg', field, group, filter], enabled, queryFn: async () => { const r = await api.post<Agg>('/query', { source, measure: { agg: 'sum', field }, group_by: [{ field: group }], filter, limit: 1000 }); const [a, b] = [r.columns[0]!.key, r.columns.at(-1)!.key]; return r.rows.map((x): [string, number] => (Array.isArray(x) ? [String(x[0]), Number(x.at(-1) ?? 0)] : [String(x[a]), Number(x[b] ?? 0)])) } })
}
export const Back = ({ href, children }: { href: string; children: ReactNode }) => <Link data-action="business.back.link" href={href} className="link">{children}</Link>
/** Page for a module: says plainly when someone has no access instead of failing request by request. */
export function Gate({ module, title, children }: { module: Module; title: string; children: ReactNode }) {
  const me = useMe(); const can = useCan()
  if (me.error) return <PageFrame title={title}><ErrorState error={me.error} retry={() => me.refetch()} /></PageFrame>
  if (!me.data) return <PageFrame title={title}><Rows n={8} /></PageFrame>
  return can(module) ? <>{children}</> : <PageFrame title={title}><Empty icon={Lock} title="You don’t have access to this" body="An owner or admin can give you access under Settings, People." /></PageFrame>
}
