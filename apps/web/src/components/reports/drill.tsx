'use client'
/** The records behind a figure, one level at a time: split it, open a part, read the records, take them along. */
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { ArrowDown, ArrowUp, ArrowUpRight, ChevronRight, Columns3, Download, Filter as FilterIcon, Link2, ListTree, Maximize2, X } from 'lucide-react'
import Link from 'next/link'
import { useRouter, useSearchParams } from 'next/navigation'
import { useDeferredValue, useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError } from '@/lib/api'
import { download, fileName } from '@/lib/csv'
import { useSchema } from '@/lib/data'
import { deeper, drillCall, drillUrl, fieldDef, readDrill, said, SIZE, ways, type Drill, type Figure } from '@/lib/drill'
import { cn, date } from '@/lib/format'
import { usePlace } from '@/lib/panes'
import { recordUrl } from '@/lib/record-url'
import { useFormat } from '@/components/charts'
import { FilterBuilder } from '@/components/filter-builder'
import { Button, Drawer, Empty, ErrorState, IconButton, OptionList, PageFrame, Pill, Popover, SearchInput, Select, Skeleton, UserAvatar } from '@/components/ui'

/** A file from a call that takes a body, such as a filtered export. */
async function save(d: Drill) {
  const [path, body] = drillCall(d, true); const res = await fetch(`/api/v1${path}`, { method: 'POST', credentials: 'same-origin', headers: { 'x-keystead': '1', 'content-type': 'application/json' }, body: JSON.stringify(body) })
  if (!res.ok) throw new ApiError(res.status, 'error', "The file couldn't be made. Try again."); download(`${fileName(d.title)}.csv`, await res.text(), 'text/csv')
}
function Value({ c, r }: { c: Figure['columns'][number]; r: Figure['rows'][number] }) {
  const fmt = useFormat(), v = r[c.key], label = r[`${c.key}_label`] as string | undefined
  if (v === null || v === undefined || v === '' || (Array.isArray(v) && !v.length)) return <span className="text-ink-3">–</span>
  if (c.kind === 'person' && typeof v === 'string') return <UserAvatar id={v} size={20} withName />
  if (c.kind === 'number' || c.sum) return <>{fmt(Number(v), c.format)}</>
  if (c.kind === 'date') { const s = typeof v === 'string' ? v : ((v as Record<string, string>).date ?? (v as Record<string, string>).start ?? ''); return <>{s ? date(s.slice(0, 10)) : '–'}</> }
  if (c.kind === 'yes_no') return <>{v ? 'Yes' : 'No'}</>
  if (c.kind === 'option' && r[`${c.key}_color`]) return <Pill color={r[`${c.key}_color`] as string}>{label}</Pill>
  return <>{label ?? (typeof v === 'object' ? JSON.stringify(v) : said(String(v)))}</>
}
/** `go` opens another level and is remembered by Back; `tune` changes how this one looks. */
export function DrillView({ d, go, tune }: { d: Drill; go: (d: Drill) => void; tune: (p: Partial<Drill>) => void }) {
  const fmt = useFormat(), res = useSchema().data?.resources, [text, setText] = useState(d.q ?? ''), typed = useDeferredValue(text), [saving, setSaving] = useState(false)
  useEffect(() => { const t = setTimeout(() => { if ((d.q ?? '') !== typed) tune({ q: typed || undefined, page: undefined }) }, 250); return () => clearTimeout(t) }, [typed]) // eslint-disable-line react-hooks/exhaustive-deps -- only what is typed
  const q = useQuery({ queryKey: ['drill', drillCall(d)], placeholderData: keepPreviousData, staleTime: 30_000, queryFn: () => { const [path, body] = drillCall(d); return api.post<Figure>(path, body) } }), f = q.data
  if (q.error && !f) return <ErrorState error={q.error} retry={() => q.refetch()} />
  if (!f) return <div className="grid gap-3"><Skeleton className="h-14 w-60" /><Skeleton className="h-8" /><Skeleton className="h-72" /></div>
  // Groups the figure already came with can't be closed one by one, so the trail starts after them.
  const own = d.path.length, first = f.trail.length - own, by = d.by && f.columns[0]?.key === d.by.split(':')[0] ? f.columns[0] : null, numeric = (c: Figure['columns'][number]) => c.kind === 'number' || c.sum || ['money', 'percent', 'hours', 'minutes', 'number'].includes(c.format ?? '')
  const shown = f.columns.map((c) => c.key).filter((k) => f.fields.some((x) => x.key === k)), sorted = (k: string) => (d.sort === k ? 'ascending' : d.sort === `-${k}` ? 'descending' : undefined), max = Math.max(0, ...f.rows.map((r) => Math.abs(Number(r.value ?? 0)))), sortBy = (k: string, num: boolean) => tune({ sort: sorted(k) === undefined ? (num ? `-${k}` : k) : sorted(k) === (num ? 'descending' : 'ascending') ? (num ? k : `-${k}`) : undefined, page: undefined })
  // The amount stands right after the name: beside a report there is no room for every column.
  const next = ways(f), cols = by ? f.columns : [...f.columns.slice(0, 1), ...f.columns.slice(1).filter((c) => c.sum), ...f.columns.slice(1).filter((c) => !c.sum)]
  return <div className={cn('grid gap-4 transition-opacity', q.isPlaceholderData && 'opacity-60')} aria-busy={q.isFetching}>
    <div><p className="text-sm text-ink-2">{f.value_label}</p><p className="text-3xl font-semibold tracking-tight">{fmt(typeof f.value === 'string' ? Number(f.value) : f.value, f.format)}</p>
      <nav aria-label="What is open" className="mt-1.5 flex flex-wrap items-center gap-1 text-sm"><button data-action="reports.drill.back-to-everything" disabled={!own} onClick={() => go({ ...d, path: [], by: undefined, sort: undefined, page: undefined })} className="rounded px-1 text-ink-2 enabled:hover:bg-hover enabled:hover:text-ink disabled:text-ink">{first > 0 ? f.trail.slice(0, first).map((t) => said(String(t.value_label))).join(', ') : 'Everything'}</button>
        {f.trail.slice(first).map((t, i) => <span key={i} className="flex items-center gap-1"><ChevronRight className="size-3.5 text-ink-3" aria-hidden /><button data-action="reports.drill.back-to-level" data-item={t.field} disabled={i === own - 1 && !d.by} onClick={() => go({ ...d, path: d.path.slice(0, i + 1), by: undefined, sort: undefined, page: undefined })} className="rounded px-1 text-ink-2 enabled:hover:bg-hover enabled:hover:text-ink disabled:font-medium disabled:text-ink"><span className="text-ink-3">{t.label}: </span>{said(String(t.value_label))}</button></span>)}</nav></div>
    <div className="flex flex-wrap items-center gap-2"><SearchInput data-action="reports.drill.search" value={text} onChange={setText} placeholder="Search these records" className="w-52" />
      <Select data-action="reports.drill.split-by" aria-label="Split by" className="h-8 w-48" clearable placeholder="Split by" value={d.by ?? null} options={next.some((w) => w.value === d.by) || !d.by ? next : [{ value: d.by, label: f.columns[0]?.label ?? d.by }, ...next]} onChange={(v) => (v ? go({ ...d, by: v, sort: undefined, page: undefined }) : tune({ by: undefined, sort: undefined }))} />
      <Popover className="w-[min(560px,92vw)] p-3" trigger={<Button data-action="reports.drill.filter" icon={FilterIcon} aria-pressed={!!d.filter && Object.keys(d.filter).length > 0}>Filter</Button>}><FilterBuilder fields={f.fields.map(fieldDef)} value={d.filter} onChange={(filter) => tune({ filter, page: undefined })} empty="Every record behind this figure is shown." /></Popover>
      {!by && <Popover trigger={<Button data-action="reports.drill.columns" icon={Columns3}>Columns</Button>}><OptionList multiple search data-action="reports.drill.column" options={f.fields.filter((x) => x.key !== 'id').map((x) => ({ value: x.key, label: x.label }))} value={shown} onPick={(k) => { const c = shown.includes(k) ? shown.filter((x) => x !== k) : [...shown, k]; tune({ cols: c.length ? c : undefined }) }} /></Popover>}
      <Button data-action="dashboards.drill.export-csv" icon={Download} loading={saving} disabled={!f.count} onClick={() => { setSaving(true); save(d).catch((e: Error) => toast.error(e.message)).finally(() => setSaving(false)) }}>Export CSV</Button></div>
    {f.own && <p className="text-sm text-ink-2">You see your own records only.</p>}{q.error && <p role="alert" className="text-sm text-danger">{q.error.message}</p>}
    {!f.rows.length ? <Empty icon={ListTree} title="Nothing here" body={d.q || d.filter ? 'No record matches your search and filter.' : 'No records make up this figure.'} /> : <div className="card overflow-x-auto"><table className="w-full text-sm"><thead><tr className="border-b border-line text-xs text-ink-3">{cols.map((c) => { const on = sorted(c.key), n = numeric(c); return <th key={c.key} data-item={c.key} aria-sort={on} className={cn('h-9 px-3 font-medium whitespace-nowrap', n ? 'text-right' : 'text-left')}>{by && c.key === 'records' ? c.label : <button data-action="reports.drill.sort" data-item={c.key} onClick={() => sortBy(c.key, !!n)} className="inline-flex items-center gap-1 hover:text-ink">{c.label}{on && (on === 'descending' ? <ArrowDown className="size-3" /> : <ArrowUp className="size-3" />)}</button>}</th> })}{by && <th className="w-1/3 max-sm:hidden"><span className="sr-only">Share</span></th>}</tr></thead>
      <tbody>{by ? f.rows.map((r, i) => <tr key={i} className="h-10 border-b border-line last:border-0 hover:bg-hover">{cols.map((c, k) => <td key={c.key} data-item={c.key} className={cn('max-w-80 truncate px-3', numeric(c) ? 'text-right whitespace-nowrap' : 'text-left', k ? 'text-ink-2' : 'font-medium')}>{k === 0 ? <button data-action="reports.drill.open-group" className="max-w-full truncate text-left hover:underline" onClick={() => go(deeper(d, r[by.key]))}>{r[by.key] === null && !r[`${by.key}_label`] ? 'Empty' : said(String(r[`${by.key}_label`] ?? r[by.key]))}</button> : fmt(Number(r[c.key] ?? 0), c.format)}</td>)}<td className="px-3 max-sm:hidden" aria-hidden><span className="block h-2 rounded-sm bg-accent" style={{ width: `${max ? (Math.abs(Number(r.value ?? 0)) / max) * 100 : 0}%`, opacity: Number(r.value ?? 0) < 0 ? 0.35 : 1 }} /></td></tr>)
        : f.rows.map((r, i) => { const to = r._record ? recordUrl(r._record.type, r._record.id, res) : null; return <tr key={r._record ? `${r._record.type}${r._record.id}${i}` : i} className="h-10 border-b border-line last:border-0 hover:bg-hover">{cols.map((c, k) => <td key={c.key} data-item={c.key} className={cn('max-w-72 truncate px-3', numeric(c) ? 'text-right whitespace-nowrap' : 'text-left', k ? 'text-ink-2' : 'font-medium', numeric(c) && Number(r[c.key]) < 0 && 'text-danger')}>{k === 0 && to ? <Link data-action="reports.drill.open-record" href={to} className="inline-flex max-w-full items-center gap-1 hover:underline"><span className="truncate"><Value c={c} r={r} /></span><ArrowUpRight className="size-3.5 shrink-0 text-ink-3" aria-hidden /></Link> : <Value c={c} r={r} />}</td>)}</tr> })}</tbody></table></div>}
    <div className="flex flex-wrap items-center gap-2 text-sm text-ink-2"><span className="flex-1">{by ? `${f.count} ${f.count === 1 ? 'group' : 'groups'}` : `${f.count.toLocaleString()} ${f.count === 1 ? 'record' : 'records'}`}{f.adds_up && !by && f.format && f.count > 0 ? `, ${fmt(Number(f.value), f.format)} together` : ''}</span>{!by && f.count > SIZE && <><span>{(d.page ?? 0) * SIZE + 1}–{Math.min(f.count, ((d.page ?? 0) + 1) * SIZE)}</span><Button data-action="dashboards.drill.previous" disabled={!d.page} onClick={() => tune({ page: (d.page ?? 0) - 1 || undefined })}>Previous</Button><Button data-action="dashboards.drill.next" disabled={((d.page ?? 0) + 1) * SIZE >= f.count} onClick={() => tune({ page: (d.page ?? 0) + 1 })}>Next</Button></>}</div></div>
}
const copy = (d: Drill) => navigator.clipboard.writeText(location.origin + drillUrl(d)).then(() => toast('Link copied'), () => toast.error("The link couldn't be copied"))
/** The one panel open in each pane. The page stays usable beside it, so clicking another figure replaces it. */
const OPEN = new Map<string, () => void>()
/** Beside what was clicked, so nobody loses their place. */
export function DrillDrawer({ start, onClose }: { start: Drill | null; onClose: () => void }) {
  const [d, setD] = useState<Drill | null>(null), now = d ?? start, router = useRouter(); const close = () => { setD(null); onClose() }, pane = usePlace().id, shut = useRef(close); shut.current = close
  useEffect(() => { if (!start) return; setD(null); const mine = () => shut.current(), other = OPEN.get(pane); if (other) other(); OPEN.set(pane, mine); return () => { if (OPEN.get(pane) === mine) OPEN.delete(pane) } }, [start, pane])
  return <Drawer data-action="dashboards.drill.open-title" width="w-[min(980px,100vw)]" open={!!start} onOpenChange={(v) => { if (!v) close() }} title={now?.title ?? ''}>{now && <><header className="flex items-center gap-1 border-b border-line px-4 py-2.5"><h2 className="min-w-0 flex-1 truncate text-base">{now.title || 'Records'}</h2><IconButton data-action="reports.drill.copy-link" label="Copy link" icon={Link2} onClick={() => void copy(now)} /><Button data-action="reports.drill.open-as-page" variant="ghost" icon={Maximize2} onClick={() => router.push(drillUrl(now))}>Open as a page</Button><IconButton data-action="reports.drill.close" label="Close" icon={X} onClick={close} /></header><div className="min-h-0 flex-1 overflow-y-auto p-4"><DrillView d={now} go={setD} tune={(p) => setD((x) => ({ ...(x ?? now), ...p }))} /></div></>}</Drawer>
}
export function DrillPage() {
  const s = useSearchParams().get('d'), router = useRouter(), d = readDrill(s)
  if (!d) return <PageFrame title="Records" crumbs={[{ label: 'Reports', href: '/reports' }]}><Empty title="There is no figure in this address" body="Open a report and click a number to see the records behind it." /></PageFrame>
  const home = 'report' in d.ask ? { label: d.title.split(':')[0] || 'Report', href: `/reports/${d.ask.report}` } : null
  return <PageFrame title={d.title || 'Records'} icon={ListTree} crumbs={[{ label: 'Reports', href: '/reports' }, ...(home ? [home] : [])]} actions={<Button data-action="reports.drill.page.copy-link" icon={Link2} onClick={() => void copy(d)}>Copy link</Button>}><DrillView key={JSON.stringify(d.ask)} d={d} go={(n) => router.push(drillUrl(n), { scroll: false })} tune={(p) => router.replace(drillUrl({ ...d, ...p }), { scroll: false })} /></PageFrame>
}
