'use client'
/** Popover editors for values that point at something else: people, tags, items, records, docs, places. */
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { ExternalLink, Plus, X } from 'lucide-react'
import Link from 'next/link'
import { useDeferredValue, useState } from 'react'
import { toast } from 'sonner'
import { api, qs, type Page } from '@/lib/api'
import { asDeps, asList, asPeople } from '@/lib/boards/cells'
import { parseLatLng } from '@/lib/boards/map'
import { addLabels } from '@/lib/boards/overlay'
import type { Column, DepType, Item, PersonRef } from '@/lib/boards/types'
import { useResource, useSchema } from '@/lib/data'
import { HUES } from '@/lib/format'
import { Avatar, Button, FormField, Input, OptionList, Select } from '@/components/ui'
import { useBoards } from '@/components/shell'
import { useBoard } from './context'
import { useSchemaActions } from './schema'

const oops = (e: unknown) => { toast.error(e instanceof Error ? e.message : 'Something went wrong') }
export function PeoplePicker({ value, onPick, single }: { value: unknown; onPick: (v: PersonRef[] | null) => void; single?: boolean }) {
  const { people, me } = useBoard(), sel = asPeople(value), all = [...people.values()].filter((p) => p.active || sel.some((s) => s.id === p.id)).sort((a, b) => Number(b.id === me) - Number(a.id === me) || a.kind.localeCompare(b.kind) * -1 || a.name.localeCompare(b.name))
  return <div><OptionList search multiple value={sel.map((p) => p.id)} empty="No one by that name" options={all.map((p) => ({ value: p.id, label: p.id === me ? `${p.name} (you)` : p.name, hint: p.kind === 'team' ? 'Team' : undefined, icon: <Avatar name={p.name} src={p.avatar} color={p.color} size={20} className={p.kind === 'team' ? 'rounded-md!' : ''} /> }))} onPick={(id) => { const p = people.get(id)!, on = sel.some((x) => x.id === id), next = on ? sel.filter((x) => x.id !== id) : single ? [{ id, kind: p.kind }] : [...sel, { id, kind: p.kind }]; onPick(next.length ? next : null) }} />{sel.length > 0 && <Button data-action="boards.pickers.clear" size="xs" variant="ghost" className="mt-1" onClick={() => onPick(null)}>Clear</Button>}</div>
}
export function TagPicker({ value, onPick }: { value: unknown; onPick: (v: string[] | null) => void }) {
  const { names } = useBoard(), qc = useQueryClient(), sel = asList(value), put = (l: string[]) => onPick(l.length ? l : null)
  const make = async (name: string) => { try { const t = await api.post<{ id: string }>('/r/tags', { name, color: HUES[names.tags.size % HUES.length] }); await qc.invalidateQueries({ queryKey: ['tags'] }); put([...sel, t.id]) } catch (e) { oops(e) } }
  return <OptionList search multiple value={sel} empty="No tags yet. Type to create one." options={[...names.tags].map(([id, t]) => ({ value: id, label: t.name, color: t.color }))} onPick={(id) => put(sel.includes(id) ? sel.filter((x) => x !== id) : [...sel, id])} onCreate={(n) => void make(n)} />
}
/** Searches items across the given boards and remembers their names for display. */
export function useItemSearch(boards: string[], q: string, exclude?: string) {
  const dq = useDeferredValue(q)
  return useQuery({ queryKey: ['item-search', boards, dq], enabled: boards.length > 0, queryFn: async () => (await Promise.all(boards.map((b) => api.post<Page<Item>>(`/boards/${b}/items/query`, { q: dq || undefined, limit: 40 }).then((r) => r.data)))).flat(), select: (l) => l.filter((i) => i.id !== exclude) })
}
export function RelationPicker({ col, value, itemId, onPick }: { col: Column; value: unknown; itemId?: string; onPick: (v: string[] | null) => void }) {
  const { names, openItem, can } = useBoard(), [q, setQ] = useState(''), boards = col.settings.board_ids ?? [], sel = asList(value), multi = col.settings.multiple !== false, all = useBoards().data, { updateColumn } = useSchemaActions(), found = useItemSearch(boards, q, itemId)
  if (!boards.length) return <div className="grid gap-2"><p className="text-sm text-ink-2">{can.structure ? 'Choose the board this column connects to.' : "This column isn't connected to a board yet."}</p>{can.structure && <OptionList search value={[]} options={(all ?? []).map((b) => ({ value: b.id, label: b.name }))} onPick={(id) => void updateColumn(col.id, { settings: { ...col.settings, board_ids: [id] } })} />}</div>
  const put = (l: string[]) => onPick(l.length ? l : null), pick = (id: string, name?: string) => { if (name) addLabels({ [id]: name }); put(sel.includes(id) ? sel.filter((x) => x !== id) : multi ? [...sel, id] : [id]) }
  const make = async (name: string) => { try { const r = await api.post<Item>(`/boards/${boards[0]}/items`, { name }); pick(r.id, r.name) } catch (e) { oops(e) } }
  return <div>{sel.length > 0 && <ul className="mb-2 grid gap-0.5 border-b border-line pb-2">{sel.map((id) => <li key={id} data-item={id} className="flex items-center gap-1 text-sm"><button data-action="boards.pickers.untitled" onClick={() => openItem(id)} className="min-w-0 flex-1 truncate px-1.5 text-left hover:underline">{names.labels.get(id) ?? 'Untitled'}</button><Button data-action="boards.pickers.remove" size="icon" variant="ghost" className="size-6" aria-label={`Remove ${names.labels.get(id) ?? 'item'}`} icon={X} onClick={() => pick(id)} /></li>)}</ul>}
    <OptionList multiple value={sel} onSearch={setQ} onCreate={(n) => void make(n)} empty={found.isFetching ? 'Searching…' : 'No items found'} options={(found.data ?? []).map((i) => ({ value: i.id, label: i.name, hint: boards.length > 1 ? all?.find((b) => b.id === i.board_id)?.name : i.key }))} onPick={(id) => pick(id, found.data?.find((i) => i.id === id)?.name)} /></div>
}
export const recordUrl = (resource: string, id: string) => (['companies', 'projects', 'documents', 'docs', 'dashboards', 'contacts', 'deals', 'retainers'].includes(resource) ? `/${resource}/${id}` : null)
export function RecordPicker({ col, value, onPick }: { col: Column; value: unknown; onPick: (v: string[] | null) => void }) {
  const { names, can } = useBoard(), [q, setQ] = useState(''), dq = useDeferredValue(q), key = col.settings.resource, res = useResource(key ?? ''), schema = useSchema().data, { updateColumn } = useSchemaActions(), sel = asList(value), title = res?.title ?? 'name'
  const list = useQuery({ queryKey: [key, 'pick', dq], enabled: !!key, queryFn: () => api.get<Page>(`/r/${key}${qs({ q: dq, limit: 50 })}`) })
  if (!key) return can.structure ? <div><p className="mb-1 text-sm text-ink-2">Choose what this column links to.</p><OptionList search value={[]} options={(schema?.resources ?? []).map((r) => ({ value: r.key, label: r.label }))} onPick={(resource) => void updateColumn(col.id, { settings: { ...col.settings, resource } })} /></div> : <p className="text-sm text-ink-2">This column isn&apos;t set up yet.</p>
  const pick = (id: string) => { const r = list.data?.data.find((x) => x.id === id); if (r) addLabels({ [id]: String(r[title] ?? 'Untitled') }); const n = sel.includes(id) ? sel.filter((x) => x !== id) : col.settings.multiple === false ? [id] : [...sel, id]; onPick(n.length ? n : null) }
  return <div>{sel.length > 0 && <ul className="mb-2 grid gap-0.5 border-b border-line pb-2">{sel.map((id) => { const u = recordUrl(key, id), n = names.labels.get(id) ?? 'Untitled'; return <li key={id} data-item={id} className="flex items-center gap-1 text-sm">{u ? <Link data-action="boards.pickers.link" href={u} className="min-w-0 flex-1 truncate px-1.5 hover:underline">{n}</Link> : <span className="min-w-0 flex-1 truncate px-1.5">{n}</span>}<Button data-action="boards.pickers.record-picker.remove" size="icon" variant="ghost" className="size-6" aria-label={`Remove ${n}`} icon={X} onClick={() => pick(id)} /></li> })}</ul>}
    <OptionList multiple value={sel} onSearch={setQ} empty={list.isFetching ? 'Searching…' : `No ${res?.label.toLowerCase() ?? 'records'} found`} options={(list.data?.data ?? []).map((r) => ({ value: r.id, label: String(r[title] ?? 'Untitled') }))} onPick={pick} /></div>
}
export const DEP_TYPES: { value: DepType; label: string }[] = [{ value: 'FS', label: 'Finish to start' }, { value: 'SS', label: 'Start to start' }, { value: 'FF', label: 'Finish to finish' }, { value: 'SF', label: 'Start to finish' }]
export function DependencyPicker({ value, itemId, onPick }: { value: unknown; itemId: string; onPick: (v: ReturnType<typeof asDeps> | null) => void }) {
  const { boardId, names } = useBoard(), [q, setQ] = useState(''), found = useItemSearch([boardId], q, itemId), deps = asDeps(value), put = (l: typeof deps) => onPick(l.length ? l : null)
  return <div className="grid gap-2">{deps.length > 0 && <ul className="grid gap-1.5 border-b border-line pb-2">{deps.map((d) => <li key={d.id} data-item={d.id} className="grid gap-1"><span className="flex items-center gap-1 text-sm"><span className="min-w-0 flex-1 truncate font-medium">{names.labels.get(d.id) ?? 'Item'}</span><Button data-action="boards.pickers.remove-dependency" size="icon" variant="ghost" className="size-6" aria-label="Remove dependency" icon={X} onClick={() => put(deps.filter((x) => x.id !== d.id))} /></span><span className="flex gap-1.5"><Select data-action="boards.pickers.type" aria-label="Type" className="h-7.5 flex-1 text-sm" value={d.type} options={DEP_TYPES} onChange={(t) => put(deps.map((x) => (x.id === d.id ? { ...x, type: (t ?? 'FS') as DepType } : x)))} /><LagInput value={d.lag} onChange={(lag) => put(deps.map((x) => (x.id === d.id ? { ...x, lag } : x)))} /></span></li>)}</ul>}
    <div><p className="mb-1 text-xs text-ink-3">Waits for</p><OptionList multiple value={deps.map((d) => d.id)} onSearch={setQ} empty={found.isFetching ? 'Searching…' : 'No items found'} options={(found.data ?? []).map((i) => ({ value: i.id, label: i.name, hint: i.key }))} onPick={(id) => { const i = found.data?.find((x) => x.id === id); if (i) addLabels({ [id]: i.name }); put(deps.some((d) => d.id === id) ? deps.filter((d) => d.id !== id) : [...deps, { id, type: 'FS', lag: 0 }]) }} /></div></div>
}
function LagInput({ value, onChange }: { value: number; onChange: (n: number) => void }) { const [t, setT] = useState(String(value)); const save = () => { const n = Math.round(Number(t)); if (Number.isFinite(n) && n !== value) onChange(n); else setT(String(value)) }; return <Input data-action="boards.pickers.lag-in-days" aria-label="Lag in days" title="Lag in days; negative overlaps" type="number" value={t} onChange={(e) => setT(e.target.value)} onBlur={save} onKeyDown={(e) => e.key === 'Enter' && save()} className="h-7.5 w-20" /> }
export function DocPicker({ value, item, onPick }: { value: unknown; item: Item; onPick: (v: string | null) => void }) {
  const [q, setQ] = useState(''), dq = useDeferredValue(q), [busy, setBusy] = useState(false), id = value ? String(value) : null, list = useQuery({ queryKey: ['docs', 'pick', dq], queryFn: () => api.get<Page>(`/r/docs${qs({ q: dq, limit: 30, filter: { field: 'kind', op: 'eq', value: 'doc' } })}`) })
  const make = async (title: string) => { setBusy(true); try { const d = await api.post<{ id: string }>('/r/docs', { kind: 'doc', title, object_type: 'item', object_id: item.id }); addLabels({ [d.id]: title }); onPick(d.id) } catch (e) { oops(e) } finally { setBusy(false) } }
  return <div className="grid gap-2">{id ? <div className="flex gap-2"><Link data-action="boards.pickers.open-doc" href={`/docs/${id}`} className="inline-flex h-7.5 flex-1 items-center justify-center gap-1.5 rounded-md bg-accent text-sm font-medium text-on-accent hover:bg-accent-hover"><ExternalLink className="size-4" />Open doc</Link><Button data-action="boards.pickers.unlink" onClick={() => onPick(null)}>Unlink</Button></div> : <Button data-action="boards.pickers.new-doc-for-this-item" icon={Plus} loading={busy} onClick={() => void make(item.name)}>New doc for this item</Button>}
    <OptionList value={id ? [id] : []} onSearch={setQ} onCreate={(t) => void make(t)} empty={list.isFetching ? 'Searching…' : 'No docs found'} options={(list.data?.data ?? []).map((d) => ({ value: d.id, label: String(d.title) }))} onPick={(d) => { addLabels({ [d]: String(list.data?.data.find((x) => x.id === d)?.title ?? 'Doc') }); onPick(d) }} /></div>
}
type Place = { address?: string; lat?: number; lng?: number }
export function LocationEditor({ value, onSave }: { value: Place | null; onSave: (v: Place | null) => void }) {
  const [a, setA] = useState(value?.address ?? ''), [c, setC] = useState(typeof value?.lat === 'number' ? `${value.lat}, ${value.lng}` : ''), pos = parseLatLng(c), bad = !!c.trim() && !pos
  const save = () => { if (bad) return; const v = { ...(a.trim() ? { address: a.trim() } : {}), ...(pos ?? {}) }; onSave(Object.keys(v).length ? v : null) }
  return <form className="grid gap-2.5" onSubmit={(e) => { e.preventDefault(); save() }}><FormField label="Address">{(p) => <Input data-action="boards.pickers.address" {...p} autoFocus value={a} onChange={(e) => { setA(e.target.value); const l = parseLatLng(e.target.value); if (l && !c) setC(`${l.lat}, ${l.lng}`) }} placeholder="12 Harbour St, Bristol" />}</FormField><FormField label="Coordinates" hint="Latitude, longitude. Needed to place it on the map." error={bad ? 'Write it like 51.4545, -2.5879' : undefined}>{(p) => <Input data-action="boards.pickers.coordinates" {...p} value={c} onChange={(e) => setC(e.target.value)} placeholder="51.4545, -2.5879" />}</FormField><div className="flex justify-end gap-2">{value && <Button data-action="boards.pickers.location-editor.clear" onClick={() => onSave(null)}>Clear</Button>}<Button data-action="boards.pickers.save" type="submit" variant="primary">Save</Button></div></form>
}
