'use client'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { List, Network, PanelRight, Waypoints, X } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useMemo, useRef, useState } from 'react'
import { toast } from 'sonner'
import { api, qs } from '@/lib/api'
import { ago, cn } from '@/lib/format'
import { around, join, NOTHING, without, type XEdge, type XGraph, type XMore, type XNode } from '@/lib/explore'
import { recordUrl } from '@/lib/record-url'
import { useSchema } from '@/lib/data'
import { Icon } from '@/components/icon'
import { useOpen } from '@/components/shell/panes'
import { Button, buttonClass, Empty, ErrorState, IconButton, Select, Skeleton } from '@/components/ui'
import { useKinds, type KindOf } from './kinds'
import { Picture, type PictureHandle } from './picture'
export type Start = { type: string; id: string }
type Found = XGraph & { found: boolean; steps: number | null; complete: boolean; through_people?: boolean }
type Trail = { to: XNode; answer: Found }
const Mark = ({ type, kinds }: { type: string; kinds: KindOf }) => <span style={{ color: kinds(type).color }} className="shrink-0"><Icon name={kinds(type).icon} className="size-4" /></span>
/** How a neighbour is connected, in words: the field's own name, or what the neighbour is to this record. */
const says = (e: XEdge, out: boolean, other: XNode, me: XNode, kinds: KindOf) => (out || e.key === 'mention' ? (out ? e.name : 'Mentioned in') : [kinds(me.type).name, 'Company'].includes(e.name) ? kinds(other.type).name : `${kinds(other.type).name}, ${e.name.toLowerCase()}`)

/** Picks any record by typing its name. */
export function FindRecord({ onPick, placeholder, not, className, 'data-action': id }: { onPick: (n: XNode) => void; placeholder: string; not?: string; className?: string; 'data-action': string }) {
  const [q, setQ] = useState(''), kinds = useKinds(), r = useQuery({ queryKey: ['graph', 'search', q], enabled: q.trim().length > 1, placeholderData: (x) => x, queryFn: () => api.get<{ nodes: XNode[] }>(`/graph/search${qs({ q, limit: 20 })}`) }), list = q.trim().length > 1 ? (r.data?.nodes ?? []).filter((n) => n.id !== not) : []
  return <Select data-action={id} aria-label={placeholder} className={className} value={null} placeholder={placeholder} onSearch={setQ} options={list.map((n) => ({ value: n.id, label: n.title || kinds(n.type).name, hint: kinds(n.type).name, icon: <Mark type={n.type} kinds={kinds} /> }))} onChange={(v) => { const n = list.find((x) => x.id === v); if (n) onPick(n) }} />
}

/** Records and what connects them: a picture, the same as text, and what is known about the one selected. */
export function Explorer({ start, to, embedded, onStart }: { start: Start | null; to?: Start | null; embedded?: boolean; onStart?: (n: XNode) => void }) {
  const qc = useQueryClient(), kinds = useKinds(), pic = useRef<PictureHandle>(null), key = start ? `${start.type}:${start.id}` : 'recent'
  const first = useQuery({ queryKey: ['graph', 'start', key], queryFn: () => api.get<XGraph>(start ? `/graph/${start.type}/${start.id}` : '/graph') })
  const [added, setAdded] = useState<XGraph[]>([]), [opened, setOpened] = useState<Set<string>>(new Set()), [sel, setSel] = useState<string | null>(start?.id ?? null), [off, setOff] = useState<Set<string>>(new Set()), [list, setList] = useState(false), [busy, setBusy] = useState(false), [trail, setTrail] = useState<Trail | null>(null)
  useEffect(() => { setAdded([]); setOpened(new Set(start ? [start.id] : [])); setSel(start?.id ?? null); setOff(new Set()); setTrail(null) }, [key]) // eslint-disable-line react-hooks/exhaustive-deps -- a new start is a new picture
  const all = useMemo(() => added.reduce(join, first.data ?? NOTHING), [first.data, added]), g = useMemo(() => without(all, off, start?.id), [all, off, start?.id]), me = all.nodes.find((n) => n.id === sel)
  const kindsHere = useMemo(() => { const m = new Map<string, number>(); for (const n of all.nodes) m.set(n.type, (m.get(n.type) ?? 0) + 1); return [...m].sort((a, b) => b[1] - a[1]) }, [all.nodes])
  const pull = async (path: string, then?: () => void) => { setBusy(true); try { const r = await qc.fetchQuery({ queryKey: ['graph', path], queryFn: () => api.get<XGraph>(path), staleTime: 30_000 }); setAdded((a) => [...a, r]); then?.() } catch (e) { toast.error(e instanceof Error ? e.message : "This didn't load") } finally { setBusy(false) } }
  const expand = (id: string) => { const n = all.nodes.find((x) => x.id === id); if (n && !opened.has(id) && !busy) void pull(`/graph/${n.type}/${id}`, () => setOpened((s) => new Set(s).add(id))) }
  const rest = (m: XMore) => { const n = all.nodes.find((x) => x.id === m.id); if (n) void pull(`/graph/${n.type}/${m.id}${qs({ kinds: m.type, each: Math.min(500, m.total), limit: 500 })}`) }
  const connect = async (from: Start, b: XNode) => { setBusy(true); try { const r = await api.get<Found>(`/graph/path${qs({ from: `${from.type}:${from.id}`, to: `${b.type}:${b.id}`, max: 6 })}`); setAdded((a) => [...a, { nodes: r.nodes, edges: r.edges, more: [] }]); setTrail({ to: r.nodes.at(-1) ?? b, answer: r }) } catch (e) { toast.error(e instanceof Error ? e.message : "This didn't load") } finally { setBusy(false) } }
  const ready = !!first.data; useEffect(() => { if (ready && start && to) void connect(start, { ...to, title: '' }) }, [ready, key, to?.id]) // eslint-disable-line react-hooks/exhaustive-deps -- once per address
  const pick = (id: string | null) => { setSel(id); if (id !== sel) setTrail(null) }

  if (first.isPending) return <Skeleton className={embedded ? 'h-96' : 'h-[70vh]'} />; if (first.error) return <ErrorState error={first.error} retry={() => void first.refetch()} />
  if (all.nodes.length < (start ? 2 : 1)) return <Empty icon={Waypoints} title={start ? 'Nothing is connected to this yet' : 'Nothing to show yet'} body={start ? 'Clients, projects, items, people, files and mentions appear here by themselves as soon as they are linked to it.' : 'Add a client or a project, or bring in your data. What belongs together shows up here by itself.'} />
  return <div className="@container flex h-full min-h-0 flex-col gap-3">
    <div className="flex flex-wrap items-center gap-1.5">
      <div role="group" aria-label="View" className="mr-1 flex rounded-md border border-line">{([[false, 'Picture', Network], [true, 'List', List]] as const).map(([v, name, I]) => <button key={name} data-item={name} data-action="graph.explorer.view" data-value={name.toLowerCase()} aria-pressed={list === v} onClick={() => setList(v)} className={cn('flex h-7.5 items-center gap-1.5 rounded-md px-2.5 text-sm font-medium', list === v ? 'bg-active' : 'text-ink-2 hover:bg-hover')}><I className="size-4" />{name}</button>)}</div>
      {kindsHere.map(([t, n]) => { const on = !off.has(t); return <button key={t} data-item={t} data-action="graph.explorer.kind" data-value={t} aria-pressed={on} title={on ? `Hide ${kinds(t).plural.toLowerCase()}` : `Show ${kinds(t).plural.toLowerCase()}`} onClick={() => setOff((s) => { const x = new Set(s); if (on) x.add(t); else x.delete(t); return x })} className={cn('flex h-7.5 items-center gap-1.5 rounded-full border border-line px-2.5 text-xs hover:bg-hover', !on && 'text-ink-3 line-through opacity-70')}><Mark type={t} kinds={kinds} />{kinds(t).plural}<span className="text-ink-3">{n}</span></button> })}
      <span role="status" className="sr-only">{busy ? 'Loading' : `${g.nodes.length} records, ${g.edges.length} connections`}</span>
    </div>
    <div className={cn('grid min-h-0 flex-1 gap-4 @3xl:grid-cols-[minmax(0,1fr)_18rem]', embedded && 'content-start')}>
      {list ? <AsList g={g} kinds={kinds} selected={sel} onSelect={pick} className={embedded ? 'max-h-[34rem]' : ''} /> : <div className={embedded ? 'h-[26rem] sm:h-[30rem]' : 'h-[58dvh] min-h-[22rem] @3xl:h-auto @3xl:min-h-[26rem]'}><Picture ref={pic} g={g} centre={start?.id ?? null} opened={opened} selected={sel} trail={trail?.answer.edges} kinds={kinds} label={start ? `What ${all.nodes[0]!.title || 'this record'} is connected to` : 'What changed last, and what connects it'} onSelect={pick} onOpen={expand} /></div>}
      <aside aria-label="Selected record" data-region="graph.selected" className="min-h-0 overflow-y-auto text-sm">{me ? <About key={me.id} me={me} g={all} kinds={kinds} open={opened.has(me.id)} busy={busy} here={!!embedded && start?.id === me.id} centre={start?.id === me.id} trail={trail} onSelect={(id) => { pick(id); pic.current?.focus(id) }} onExpand={() => expand(me.id)} onRest={rest} onStart={onStart} onConnect={(b) => void connect(me, b)} onForget={() => setTrail(null)} /> : <p className="text-ink-2">Select a record to see how it is connected. Double-click one to bring in what it is connected to.</p>}</aside>
    </div>
  </div>
}

function About({ me, g, kinds, open, busy, here, centre, trail, onSelect, onExpand, onRest, onStart, onConnect, onForget }: { me: XNode; g: XGraph; kinds: KindOf; open: boolean; busy: boolean; /** Its own page is what's on screen. */ here: boolean; centre: boolean; trail: Trail | null; onSelect: (id: string) => void; onExpand: () => void; onRest: (m: XMore) => void; onStart?: (n: XNode) => void; onConnect: (n: XNode) => void; onForget: () => void }) {
  const go = useOpen(), res = useSchema().data?.resources, url = me.type === 'user' || here ? null : me.url ?? recordUrl(me.type, me.id, res), near = around(g, me.id), groups = new Map<string, typeof near>(); for (const x of near) { const k = says(x.edge, x.out, x.node, me, kinds); groups.set(k, [...(groups.get(k) ?? []), x]) }
  const left = g.more.filter((m) => m.id === me.id), file = me.type === 'file'
  return <div className="grid gap-4">
    <div><p className="flex items-center gap-1.5 text-ink-2"><Mark type={me.type} kinds={kinds} />{kinds(me.type).name}</p><h2 className="mt-0.5 text-lg [overflow-wrap:anywhere]">{me.title || kinds(me.type).name}</h2>{(me.detail || me.updated_at) && <p className="text-ink-3">{[me.detail, me.updated_at && `changed ${ago(me.updated_at)}`].filter(Boolean).join(' · ')}</p>}</div>
    <div className="flex flex-wrap gap-2">{!open && <Button data-action="graph.explorer.show-connections" icon={Network} loading={busy} onClick={onExpand}>Show its connections</Button>}
      {url && <Link data-action="graph.explorer.open" href={url} {...(file ? { target: '_blank', prefetch: false } : {})} className={buttonClass()}>Open</Link>}{url && !file && <IconButton data-action="graph.explorer.open-beside" label="Open beside" icon={PanelRight} onClick={() => go.beside(url, me.title)} />}
      {onStart && !centre && <Button data-action="graph.explorer.start-here" onClick={() => onStart(me)}>Start from here</Button>}</div>
    {trail ? <Steps trail={trail} from={me} kinds={kinds} onSelect={onSelect} onForget={onForget} /> : <FindRecord data-action="graph.explorer.connected-to" placeholder="How is it connected to…" not={me.id} onPick={onConnect} />}
    {!trail && [...groups].map(([name, l]) => <section key={name}><h3 className="mb-1 text-sm text-ink-2">{name} {l.length > 1 && <span className="font-normal text-ink-3">{l.length}</span>}</h3><ul className="grid gap-0.5">{l.map(({ node, edge }) => <li key={`${node.id}${edge.key}`} data-item={node.id}><button data-action="graph.explorer.neighbour" onClick={() => onSelect(node.id)} title={`Kept in the field “${edge.source.field.replace(/_id$/, '').replace(/_/g, ' ')}” of this ${kinds(edge.source.type).name.toLowerCase()}`} className="flex w-full items-center gap-2 rounded-md px-1.5 py-1 text-left hover:bg-hover"><Mark type={node.type} kinds={kinds} /><span className="min-w-0 flex-1 truncate">{node.title || kinds(node.type).name}</span></button></li>)}</ul></section>)}
    {!trail && left.map((m) => <Button key={m.key} data-item={m.key} data-action="graph.explorer.show-more" data-value={m.key} loading={busy} onClick={() => onRest(m)}>{m.count} more {m.label.toLowerCase()}</Button>)}
    {!trail && !near.length && open && <p className="text-ink-3">Nothing else is connected to it.</p>}
  </div>
}

/** The way between two records, one step after the other. */
function Steps({ trail: { to, answer: a }, from, kinds, onSelect, onForget }: { trail: Trail; from: XNode; kinds: KindOf; onSelect: (id: string) => void; onForget: () => void }) {
  const name = to.title || kinds(to.type).name
  return <section aria-live="polite"><div className="flex items-start gap-1"><h3 className="min-w-0 flex-1">{a.found ? `${a.steps === 1 ? 'Directly connected to' : `${a.steps} steps to`} ${name}` : `No connection to ${name}`}</h3><IconButton data-action="graph.explorer.forget-path" label="Back to the connections" icon={X} onClick={onForget} /></div>
    {!a.found && <p className="text-ink-2">{a.complete ? 'Nothing you can see connects them within six steps.' : 'There was too much to look through all of it.'}</p>}{a.through_people && <p className="text-ink-2">They only have a person in common.</p>}
    <ol className="mt-2 grid gap-1">{a.found && a.nodes.map((n, i) => { const e = a.edges[i - 1]; return <li key={n.id} data-item={n.id}>{e && <p className="ml-3.5 border-l border-line-strong py-0.5 pl-4 text-xs text-ink-3">{e.name}</p>}<button data-action="graph.explorer.step" disabled={n.id === from.id} onClick={() => onSelect(n.id)} className="flex w-full items-center gap-2 rounded-md px-1.5 py-1 text-left hover:bg-hover disabled:hover:bg-transparent"><Mark type={n.type} kinds={kinds} /><span className="min-w-0 truncate">{n.title || kinds(n.type).name}</span></button></li> })}</ol></section>
}

/** The same as the picture, for reading: every record under its kind, with what it is connected to. */
function AsList({ g, kinds, selected, onSelect, className }: { g: XGraph; kinds: KindOf; selected: string | null; onSelect: (id: string) => void; className?: string }) {
  const by = new Map<string, XNode[]>(); for (const n of g.nodes) by.set(n.type, [...(by.get(n.type) ?? []), n]); const near = useMemo(() => { const m = new Map<string, string[]>(), names = new Map(g.nodes.map((n) => [n.id, n.title])); for (const e of g.edges) for (const [a, b] of [[e.from, e.to], [e.to, e.from]] as const) m.set(a, [...(m.get(a) ?? []), names.get(b) || '']); return m }, [g])
  return <div className={cn('min-h-0 overflow-y-auto rounded-lg border border-line', className)}>{[...by].map(([t, l]) => <section key={t} aria-label={kinds(t).plural}><h3 className="sticky top-0 flex items-center gap-2 border-b border-line bg-surface px-3 py-1.5 text-sm"><Mark type={t} kinds={kinds} />{kinds(t).plural}<span className="font-normal text-ink-3">{l.length}</span></h3><ul className="divide-y divide-line">{l.map((n) => { const c = [...new Set((near.get(n.id) ?? []).filter(Boolean))]; return <li key={n.id} data-item={n.id}><button data-action="graph.explorer.row" aria-pressed={selected === n.id} onClick={() => onSelect(n.id)} className={cn('grid w-full gap-x-4 px-3 py-1.5 text-left text-sm hover:bg-hover sm:grid-cols-[minmax(0,2fr)_minmax(0,3fr)]', selected === n.id && 'bg-active')}><span className="truncate font-medium">{n.title || kinds(n.type).name}</span><span className="truncate text-ink-3">{c.length ? `Connected to ${c.slice(0, 4).join(', ')}${c.length > 4 ? ` and ${c.length - 4} more` : ''}` : n.detail}</span></button></li> })}</ul></section>)}</div>
}
