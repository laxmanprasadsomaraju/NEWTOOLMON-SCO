'use client'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { Bookmark, Check, CircleHelp, Lock, Trash2, X } from 'lucide-react'
import { useDeferredValue, useState } from 'react'
import { toast } from 'sonner'
import { api, qs, type Page, type Row } from '@/lib/api'
import { useAction, useMembers, useResource, useSchema } from '@/lib/data'
import { useFields } from '@/lib/fields'
import { date } from '@/lib/format'
import { useRows } from '@/lib/rows'
import { choose, chosenFor, free, held, isSet, PERIODS, rangeOf, USUAL, type Control, type DashFilters } from '@/lib/widgets'
import { MultiSelect } from '@/components/filter-builder'
import { Avatar, Button, Checkbox, Dialog, FormField, IconButton, Input, OptionList, Popover, Select, Tip } from '@/components/ui'

/** Several records of one kind, found by typing. */
export function RefMulti({ of, value, onChange, label, 'data-action': act, 'data-item': item }: { of: string; value: string[]; onChange: (v: string[]) => void; label: string; 'data-action'?: string; 'data-item'?: string }) {
  const [text, setText] = useState(''), q = useDeferredValue(text), res = useResource(of), special = of === 'boards' || of === 'items', title = res?.title ?? 'name'
  const find = (p: { q?: string; ids?: string[] }) => (special ? api.get<{ results: { id: string; title: string }[] }>(`/search${qs({ q: p.q || ' ', types: of === 'boards' ? 'board' : 'item' })}`).then((r) => r.results.map((x) => ({ value: x.id, label: x.title }))) : api.get<Page>(`/r/${of}${qs({ q: p.q, limit: 50, filter: p.ids && { field: 'id', op: 'in', value: p.ids } })}`).then((r) => r.data.map((x) => ({ value: x.id, label: String(x[title] ?? 'Untitled') }))))
  const found = useQuery({ queryKey: [of, 'pick-many', q], queryFn: () => find({ q }), placeholderData: keepPreviousData }).data ?? [], named = useQuery({ queryKey: [of, 'names', value], enabled: value.length > 0, queryFn: () => find({ ids: special ? undefined : value }), placeholderData: keepPreviousData }).data ?? [], all = [...new Map([...named.filter((n) => value.includes(n.value)), ...found].map((o) => [o.value, o])).values()], names = value.map((v) => all.find((o) => o.value === v)?.label).filter(Boolean)
  return <Popover trigger={<button type="button" data-action={act} data-item={item} aria-label={label} className="field flex h-7.5 w-40 items-center text-left"><span className={names.length ? 'truncate' : 'truncate text-ink-3'}>{names.length ? names.join(', ') : value.length ? `${value.length} chosen` : `Any ${label.toLowerCase()}`}</span></button>}><OptionList multiple search onSearch={setText} data-action={act} options={all} value={value} onPick={(v) => onChange(value.includes(v) ? value.filter((x) => x !== v) : [...value, v])} /></Popover>
}
function Choice({ c, value, onChange }: { c: Control; value: string[]; onChange: (v: string[]) => void }) {
  const f = useFields(c.source).find((x) => x.key === c.field), members = useMembers().data ?? []
  if (c.kind === 'person') return <MultiSelect data-action="dashboards.filters.people" label={c.label} placeholder={c.key === 'people' ? 'Anyone' : `Any ${c.label.toLowerCase()}`} className="h-7.5! w-36" value={value} onChange={onChange} options={[{ value: 'me', label: 'Me' }, ...members.map((m) => ({ value: m.user_id, label: m.name, icon: <Avatar name={m.name} src={m.avatar_url} color={m.color} size={20} /> }))]} />
  if (c.key === 'project' && c.kind === 'record') return <RefMulti data-action="dashboards.filters.project" of={c.of!} label={c.label} value={value} onChange={onChange} />
  if (c.kind === 'record') return <RefMulti data-action="dashboards.filters.record" data-item={c.key} of={c.of!} label={c.label} value={value} onChange={onChange} />
  return f?.options ? <MultiSelect data-action="dashboards.filters.choice" label={c.label} placeholder={`Any ${c.label.toLowerCase()}`} className="h-7.5! w-36" value={value} onChange={onChange} options={f.options} /> : <Values c={c} value={value} onChange={onChange} />
}
/** The values a field really has, most used first. */
function Values({ c, value, onChange }: { c: Control; value: string[]; onChange: (v: string[]) => void }) {
  const q = useQuery({ queryKey: ['query', 'values', c.source, c.field], staleTime: 300_000, enabled: !!c.source && !!c.field, queryFn: () => api.post<{ rows: Record<string, unknown>[] }>('/query', { source: c.source, measure: { agg: 'count' }, group_by: [{ field: c.field }], limit: 200 }) }), options = (q.data?.rows ?? []).flatMap((r) => { const v = r[c.field!]; return v === null || v === undefined || v === '' ? [] : [{ value: String(v), label: String(r[`${c.field}_label`] ?? v) }] })
  return <MultiSelect data-action="dashboards.filters.value" label={c.label} placeholder={`Any ${c.label.toLowerCase()}`} className="h-7.5! w-36" value={value} onChange={onChange} options={[...options, ...value.filter((v) => !options.some((o) => o.value === v)).map((v) => ({ value: v, label: v }))]} />
}
/** What one filter is set to, and the means to change it. */
export function FilterValue({ c, value: f, onChange }: { c: Control; value: DashFilters; onChange: (f: DashFilters) => void }) {
  const set = (p: Partial<DashFilters>) => onChange({ ...f, ...p })
  if (c.kind !== 'period') return <Choice c={c} value={chosenFor(f, c)} onChange={(v) => onChange(choose(f, c, v))} />
  return <><Select data-action="dashboards.filters.period" aria-label={c.label} className="h-7.5 w-36" clearable placeholder="Any time" value={f.period} options={PERIODS.map(([value, label]) => ({ value, label }))} onChange={(p) => set({ period: p ?? undefined, ...(p === 'custom' ? {} : { from: undefined, to: undefined }) })} />
    {f.period === 'custom' && <><Input data-action="dashboards.filters.from" type="date" aria-label="From" className="h-7.5 w-36" value={f.from ?? ''} max={f.to} onChange={(e) => set({ from: e.target.value || undefined })} /><Input data-action="dashboards.filters.to" type="date" aria-label="To" className="h-7.5 w-36" value={f.to ?? ''} min={f.from} onChange={(e) => set({ to: e.target.value || undefined })} /></>}</>
}
/** A filter readers can't change: its name and what it is set to. */
function Held({ c, f }: { c: Control; f: DashFilters }) {
  const ids = chosenFor(f, c), members = useMembers().data ?? [], options = useFields(c.source).find((x) => x.key === c.field)?.options, res = useResource(c.of ?? ''), special = c.of === 'boards', rec = c.kind === 'record' && ids.length > 0
  const named = useQuery({ queryKey: [c.of, 'held', ids], enabled: rec, queryFn: () => (special ? Promise.all(ids.map((i) => api.get<Row>(`/boards/${i}`).catch(() => ({ id: i }) as Row))) : api.get<Page>(`/r/${c.of}${qs({ limit: 50, filter: { field: 'id', op: 'in', value: ids } })}`).then((r) => r.data)) }).data, r = c.kind === 'period' ? rangeOf(f) : null
  const say = c.kind === 'period' ? (f.period === 'custom' ? (r ? `${date(r.from)} to ${date(r.to)}` : 'Any time') : PERIODS.find(([k]) => k === f.period)?.[1] ?? 'Any time') : !ids.length ? 'All' : ids.map((v) => (c.kind === 'person' ? (v === 'me' ? 'Me' : members.find((m) => m.user_id === v)?.name) : rec ? named?.find((x) => x.id === v)?.[res?.title ?? 'name'] as string | undefined : options?.find((o) => o.value === v)?.label ?? v) ?? (rec && !named ? '…' : 'Not open to you')).join(', ')
  return <Tip label={c.about || 'Set for everyone who opens this dashboard'}><span tabIndex={0} role="note" data-region="dashboards.locked-filter" data-item={c.key} aria-label={`${c.label}: ${say}. Set for everyone.`} className="inline-flex h-7.5 max-w-72 items-center gap-1.5 rounded-md bg-sunken px-2.5 text-sm"><Lock className="size-3.5 shrink-0 text-ink-3" /><span className="text-ink-2">{c.label}</span><span className="truncate font-medium">{say}</span></span></Tip>
}
/** The filters of a page of figures. Everything chosen is visible, also what was clicked in a chart. */
export function FilterBar({ value: f, onChange, controls = USUAL, end }: { value: DashFilters; onChange: (f: DashFilters) => void; controls?: Control[]; end?: React.ReactNode }) {
  const res = useSchema().data?.resources, can = (c: Control) => c.kind !== 'record' || c.of === 'boards' || !!res?.some((r) => r.key === c.of)
  return <div className="no-print flex flex-wrap items-center gap-2">{controls.map((c) => c.locked ? <Held key={c.key} c={c} f={f} /> : can(c) && <span key={c.key} data-item={c.key} className={c.about ? 'inline-flex items-center gap-0.5' : 'contents'}><FilterValue c={c} value={f} onChange={onChange} />{c.about && <Tip label={c.about}><span tabIndex={0} role="note" aria-label={`${c.label}: ${c.about}`} className="grid size-5 place-items-center rounded text-ink-3"><CircleHelp className="size-3.5" /></span></Tip>}</span>)}
    {f.cross?.map((c) => <button key={c.key} data-action="dashboards.filters.remove-selection" data-item={c.key} onClick={() => onChange({ ...f, cross: f.cross!.filter((x) => x.key !== c.key) })} className="inline-flex h-7.5 max-w-52 items-center gap-1 rounded-md bg-accent px-2.5 text-sm text-on-accent" aria-label={`Stop filtering by ${c.label}`}><span className="truncate">{c.label}</span><X className="size-3.5 shrink-0" /></button>)}
    {isSet(free(f, controls)) && <Button data-action="dashboards.filters.clear" variant="ghost" icon={X} onClick={() => onChange(held({}, controls, f))}>Clear</Button>}{end}</div>
}

type FilterSet = { id: string; name: string; choices: DashFilters; shared: boolean; starts: boolean; mine: boolean; by?: string }
export const useFilterSets = (id: string) => useRows<FilterSet>(['filter_sets', id], `/dashboards/${id}/filter-sets`)
/** Choices worth keeping, for yourself or for everyone. One of them can be what you start with. */
export function FilterSets({ id, value, onPick, share }: { id: string; value: DashFilters; onPick: (f: DashFilters) => void; share: boolean }) {
  const sets = useFilterSets(id).data ?? [], [open, setOpen] = useState(false), [ask, setAsk] = useState(false), [name, setName] = useState(''), [shared, setShared] = useState(false), [starts, setStarts] = useState(false), path = `/dashboards/${id}/filter-sets`, { cross: _, ...choices } = value, same = (s: FilterSet) => JSON.stringify(s.choices) === JSON.stringify(choices)
  const keep = useAction((b: object) => api.post(path, b), ['filter_sets']), drop = useAction((s: string) => api.del(`/filter-sets/${s}`), ['filter_sets']), now = sets.find(same)
  return <><Popover open={open} onOpenChange={setOpen} className="w-72 p-1" trigger={<Button data-action="dashboards.filter-sets.open" variant="ghost" icon={Bookmark}>{now?.name ?? 'Saved filters'}</Button>}>{sets.length === 0 && <p className="px-2 py-1.5 text-sm text-ink-2">Keep what you filter by often, and choose what you start with.</p>}
    <ul>{sets.map((s) => <li key={s.id} data-item={s.id} className="flex items-center rounded-md hover:bg-hover"><button data-action="dashboards.filter-sets.use" data-item={s.id} onClick={() => { onPick(s.choices); setOpen(false) }} className="flex min-w-0 flex-1 items-center gap-2 px-2 py-1.5 text-left text-sm">{same(s) ? <Check className="size-4 shrink-0" /> : <span className="size-4 shrink-0" />}<span className="min-w-0 flex-1"><span className="block truncate">{s.name}</span>{(s.starts || s.shared) && <span className="block truncate text-xs text-ink-3">{[s.starts && 'You start with this', s.shared && (s.mine ? 'Shared by you' : `Shared by ${s.by}`)].filter(Boolean).join('. ')}</span>}</span></button>{s.mine && <IconButton data-action="dashboards.filter-sets.remove" data-item={s.id} label={`Remove ${s.name}`} icon={Trash2} onClick={() => drop.mutate(s.id)} />}</li>)}</ul>
    <button data-action="dashboards.filter-sets.save-these" disabled={!isSet(choices)} onClick={() => { setOpen(false); setAsk(true) }} className="mt-1 h-8 w-full rounded-md border-t border-line px-2 text-left text-sm font-medium hover:bg-hover disabled:text-ink-3">Save what is chosen now</button></Popover>
    {ask && <Dialog data-action="dashboards.filter-sets.dialog" open onOpenChange={setAsk} title="Save these filters" size="sm" footer={<><Button data-action="dashboards.filter-sets.cancel" onClick={() => setAsk(false)}>Cancel</Button><Button data-action="dashboards.filter-sets.save" variant="primary" disabled={!name.trim()} loading={keep.isPending} onClick={() => keep.mutate({ name: name.trim(), choices, shared, starts }, { onSuccess: () => { setAsk(false); setName(''); toast('Filters saved') } })}>Save filters</Button></>}><div className="grid gap-3"><FormField label="Name">{(p) => <Input data-action="dashboards.filter-sets.name" {...p} autoFocus value={name} placeholder="My clients, this quarter" onChange={(e) => setName(e.target.value)} />}</FormField>
      <label className="flex items-center gap-2 text-sm"><Checkbox data-action="dashboards.filter-sets.start-with" label="Start with these when I open this dashboard" checked={starts} onChange={setStarts} />Start with these when I open this dashboard</label>{share && <label className="flex items-center gap-2 text-sm"><Checkbox data-action="dashboards.filter-sets.share" label="Offer them to everyone who opens it" checked={shared} onChange={setShared} />Offer them to everyone who opens it</label>}</div></Dialog>}</>
}
