'use client'
import { useQuery } from '@tanstack/react-query'
import { ArrowRight, ExternalLink, Link2, Pencil, Plus, Share2, Trash2 } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { api, qs } from '@/lib/api'
import { columns, type CField, type CNote, type Full, type Lineage, type Whole } from '@/lib/context'
import { useAction } from '@/lib/data'
import { ago, cn, num } from '@/lib/format'
import { Rows } from '@/components/business'
import { Button, buttonClass, Confirm, Dialog, Empty, ErrorState, IconButton, Meter, SearchInput } from '@/components/ui'
import { NoteDialog } from './notes'
import { FieldDialog, LinkDialog, OutsideDialog } from './outside'
import { Describe, Trust } from './shared'

const show = (v: unknown) => (typeof v === 'number' ? num(v) : typeof v === 'string' ? v.slice(0, 10) : '')
/** Everything known about one table: what it is, its fields, what fills it and what relies on it. */
export function TablePage({ at, onOpen }: { at: string; onOpen: (ref: string) => void }) {
  const q = useQuery({ queryKey: ['context', 'table', at], queryFn: () => api.get<Full>(`/context/table${qs({ ref: at })}`) }), [find, setFind] = useState(''), [line, setLine] = useState<{ ref: string; name: string } | null>(null), [add, setAdd] = useState(false), [edit, setEdit] = useState(false), [field, setField] = useState<CField | 'new' | null>(null), [link, setLink] = useState(false), [gone, setGone] = useState(false)
  const all = useQuery({ queryKey: ['context', 'all'], queryFn: () => api.get<Whole>('/context') }), cut = useAction((id: string) => api.del(`/context/links/${id}`), ['context']), del = useAction((ref: string) => api.del(`/context/outside/${encodeURIComponent(ref)}`), ['context'])
  if (q.isPending) return <Rows n={8} />; if (q.error) return <ErrorState error={q.error} retry={() => void q.refetch()} />
  const t = q.data, w = find.trim().toLowerCase(), fields = t.fields.filter((f) => !w || [f.name, f.key, f.meaning, ...(f.also ?? [])].join(' ').toLowerCase().includes(w)), notes = t.notes.filter((n) => n.kind !== 'description'), outside = t.kind === 'outside', canLink = t.can_edit && !!all.data?.can_edit && (outside || all.data.tables.some((x) => x.kind === 'outside'))
  return <div className="grid gap-6 text-sm">
    <section aria-label="About" className="grid gap-3"><Describe about={t.ref} text={t.about} can={t.can_edit} certified={t.certified} from={t.about_from} />
      <p className="text-ink-2">One row is {t.row.charAt(0).toLowerCase() + t.row.slice(1)}. {outside ? `Kept in ${t.place}, described only: there is no live data from it here` : `${num(t.rows ?? 0)} ${t.rows === 1 ? 'row' : 'rows'}`}{t.changed_at ? `, changed ${ago(t.changed_at)}` : ''}.{t.also?.length ? ` Also called ${t.also.join(', ')}.` : ''}{t.why?.length ? ` ${t.why.join(', ').replace(/^./, (c) => c.toUpperCase())}.` : ''}</p>
      <div className="flex flex-wrap gap-2">{!outside && <Link data-action="context.table.open" href={t.url} className={buttonClass()}><ExternalLink />Open the records</Link>}<Button data-action="context.table.lineage" icon={Share2} onClick={() => setLine({ ref: t.ref, name: t.name })}>Where it comes from and goes</Button>{t.can_edit && <Button data-action="context.table.add-note" icon={Plus} onClick={() => setAdd(true)}>Add a rule or question</Button>}{canLink && <Button data-action="context.table.connect" icon={Link2} onClick={() => setLink(true)}>Connect</Button>}{outside && t.can_edit && <><Button data-action="context.table.edit" icon={Pencil} onClick={() => setEdit(true)}>Change</Button><Button data-action="context.table.remove" icon={Trash2} onClick={() => setGone(true)}>Remove</Button></>}</div></section>
    {notes.length > 0 && <Notes notes={notes} can={t.can_edit} title="Good to know" />}
    <section aria-label="Fields"><div className="mb-2 flex items-center gap-3"><h2 className="flex-1">Fields <span className="font-normal text-ink-3">{t.fields.length}</span></h2>{t.fields.length > 8 && <SearchInput data-action="context.table.find-field" value={find} onChange={setFind} placeholder="Find a field" />}{outside && t.can_edit && <Button data-action="context.table.add-field" icon={Plus} onClick={() => setField('new')}>Add a field</Button>}</div>
      <ul className="divide-y divide-line rounded-lg border border-line bg-surface">{fields.map((f) => <FieldRow key={f.ref} f={f} can={t.can_edit} onEdit={outside && t.can_edit ? () => setField(f) : undefined} onLineage={() => setLine({ ref: f.ref, name: `${t.name} › ${f.name}` })} onOpen={onOpen} />)}{!fields.length && <li className="px-3 py-6 text-center text-ink-3">No field goes by that name</li>}</ul>
      {t.measured?.newest_only && <p className="mt-1.5 text-xs text-ink-3">Measured on the newest 20,000 rows.</p>}</section>
    {t.links.length > 0 && <section aria-label="Links"><h2 className="mb-2">Connected to</h2><ul className="flex flex-wrap gap-1.5">{t.links.map((l, i) => <li key={l.id ?? i} data-item={l.id ?? l.other} className="flex items-center"><button data-action="context.table.link" onClick={() => onOpen(l.other)} className="flex min-h-7.5 items-center gap-1.5 rounded-full border border-line px-3 text-left hover:bg-hover">{l.said ? <span className="first-letter:uppercase">{l.said}</span> : <>{l.other_name}<span className="text-ink-3">{l.name}</span></>}</button>{l.id && t.can_edit && <IconButton data-action="context.table.unlink" label={`Remove the connection to ${l.other_name}`} icon={Trash2} onClick={() => cut.mutate(l.id!)} />}</li>)}</ul></section>}
    {t.metrics.length > 0 && <section aria-label="Metrics"><h2 className="mb-2">Metrics from it</h2><ul className="grid gap-2">{t.metrics.map((m) => <li key={m.ref} data-item={m.ref}><p className="flex flex-wrap items-center gap-2 font-medium">{m.name}<Trust certified={m.certified} /></p><p className="text-ink-2">{m.definition}</p></li>)}</ul></section>}
    <Dialog data-action="context.lineage" open={!!line} onOpenChange={(v) => !v && setLine(null)} title={line?.name ?? ''} description="What fills it, and what relies on it. Look here before you change or delete it." size="xl">{line && <LineageView at={line.ref} />}</Dialog>
    {add && <NoteDialog about={t.ref} fields={t.fields} name={t.name} onClose={() => setAdd(false)} />}{edit && <OutsideDialog was={t} onClose={() => setEdit(false)} />}{field && <FieldDialog at={t.ref} f={field === 'new' ? undefined : field} onClose={() => setField(null)} />}{link && <LinkDialog t={t} tables={all.data?.tables ?? []} onClose={() => setLink(false)} />}
    <Confirm data-action="context.table.remove.confirm" open={gone} onOpenChange={setGone} title={`Remove ${t.name}?`} body="Only the description goes, with its connections. The history can bring it back." action="Remove" loading={del.isPending} onConfirm={() => del.mutate(t.ref, { onSuccess: () => onOpen('') })} />
  </div>
}
function FieldRow({ f, can, onEdit, onLineage, onOpen }: { f: CField; can?: boolean; onEdit?: () => void; onLineage: () => void; onOpen: (ref: string) => void }) {
  const range = f.lowest !== undefined && f.highest !== undefined && show(f.lowest) !== '' ? `${show(f.lowest)} to ${show(f.highest)}${!f.unit ? '' : f.unit.includes(' ') ? `, in the ${f.unit}` : ` ${f.unit}`}` : null
  return <li data-item={f.ref} className="grid gap-x-4 gap-y-1 px-3 py-2.5 @2xl:grid-cols-[11rem_minmax(0,1fr)_8rem_auto] @2xl:items-start">
    <div className="min-w-0"><p className="font-medium [overflow-wrap:anywhere]">{f.name}</p><p className="text-xs text-ink-3">{f.links_to ? <button data-action="context.table.field-link" className="hover:underline" onClick={() => onOpen(f.links_to!)}>{f.type}</button> : f.type}{f.personal && ' · personal'}{f.formula && ` · formula${f.level === 'totals' ? ' for totals' : ''}${f.made_by ? ` by ${f.made_by}` : ''}`}</p></div>
    <div className="grid min-w-0 gap-1"><Describe about={f.ref} text={f.meaning} can={can} certified={f.certified} from={f.meaning_from} />{f.worked_out && <p className="font-mono text-xs text-ink-2 [overflow-wrap:anywhere]">{f.worked_out}</p>}{f.choices?.length ? <p className="text-xs text-ink-2">{f.choices.slice(0, 12).map((c) => c.label + (c.rows ? ` ${num(c.rows)}` : '')).join(' · ')}{f.choices.length > 12 && ` and ${f.choices.length - 12} more`}</p> : range && <p className="text-xs text-ink-2">{range}</p>}{f.used_by?.length ? <p className="text-xs text-ink-3">Used by {f.used_by.slice(0, 3).join(', ')}{f.used_by.length > 3 && ` and ${f.used_by.length - 3} more`}</p> : null}</div>
    <div className="min-w-0">{f.filled !== undefined && <><p className="mb-1 text-xs text-ink-2">{Math.round(f.filled)} % filled in</p><Meter value={f.filled} label={`${f.name} filled in`} /></>}</div>
    <span className="flex">{onEdit && <IconButton data-action="context.table.field-edit" label={`Change ${f.name}`} icon={Pencil} onClick={onEdit} />}<IconButton data-action="context.table.field-lineage" label={`Where ${f.name} comes from and goes`} icon={Share2} onClick={onLineage} /></span>
  </li>
}
export function Notes({ notes, can, title }: { notes: CNote[]; can?: boolean; title: string }) {
  const del = useAction((id: string) => api.del(`/context-notes/${id}`), ['context'])
  return <section aria-label={title}><h2 className="mb-2">{title}</h2><ul className="grid gap-2">{notes.map((n) => <li key={n.id} data-item={n.id} className="flex items-start gap-2"><div className="min-w-0 flex-1"><p className="[overflow-wrap:anywhere]"><span className="font-medium">{{ rule: 'Rule: ', caution: 'Careful: ', example: '', term: '', description: '' }[n.kind]}{n.title}{n.title && n.body && '. '}</span>{n.body}</p><p className="flex flex-wrap items-center gap-2 text-xs text-ink-3">{n.about !== 'org' && <span>{n.about_name}</span>}{n.by && <span>{n.origin_name ? `From ${n.origin_name}` : n.by}</span>}<Trust certified={n.certified} unconfirmed={n.unconfirmed} from={n.origin_name} /></p></div>{can && <IconButton data-action="context.note.delete" label="Remove" icon={Trash2} onClick={() => del.mutate(n.id)} />}</li>)}</ul></section>
}

const W = 190, GAP = 64, H = 44, ROW = 56
/** Read from left to right: what fills it, the thing itself, what relies on it. Below a certain width, the same as three lists. */
export function LineageView({ at }: { at: string }) {
  const q = useQuery({ queryKey: ['context', 'lineage', at], queryFn: () => api.get<Lineage>(`/context/lineage${qs({ ref: at })}`) })
  if (q.isPending) return <Rows n={4} />; if (q.error) return <ErrorState error={q.error} retry={() => void q.refetch()} />; if (q.data.nodes.length < 2) return <Empty icon={Share2} title="Nothing else touches it" body="No import, form, automation or formula fills it, and no metric or report reads it." />
  const cols = columns(q.data), ids = [...new Set(cols.map((c) => c.col))], tall = Math.max(...ids.map((c) => cols.filter((x) => x.col === c).length)), place = new Map<string, { x: number; y: number }>()
  for (const [i, c] of ids.entries()) { const l = cols.filter((x) => x.col === c); l.forEach((x, k) => place.set(x.n.id, { x: i * (W + GAP), y: ((tall - l.length) / 2 + k) * ROW })) }
  const box = (n: Lineage['nodes'][number], here: boolean) => { const inner = <><span className="block truncate font-medium">{n.name}</span><span className="block truncate text-xs text-ink-3">{n.kind}{n.detail ? ` · ${n.detail}` : ''}</span></>, c = cn('block h-full w-full rounded-md border bg-surface px-2.5 py-1 text-left text-sm', here ? 'border-ink' : 'border-line-strong', n.url && 'hover:bg-hover'); return n.url ? <Link data-action="context.lineage.open" title={n.name} href={n.url} className={c}>{inner}</Link> : <div title={n.name} className={c}>{inner}</div> }
  return <div className="@container">
    <div className="hidden overflow-x-auto @xl:block"><div className="relative" style={{ width: ids.length * (W + GAP) - GAP, height: tall * ROW }}>
      <svg aria-hidden className="absolute inset-0 size-full overflow-visible">{q.data.edges.map((e, i) => { const a = place.get(e.from), b = place.get(e.to); if (!a || !b) return null; const x1 = a.x + W, y1 = a.y + H / 2, x2 = b.x, y2 = b.y + H / 2, m = (x1 + x2) / 2; return <path key={i} d={`M${x1} ${y1}C${m} ${y1} ${m} ${y2} ${x2} ${y2}`} fill="none" stroke="var(--line-strong)" strokeWidth="1.4" /> })}</svg>
      {cols.map(({ n }) => <div key={n.id} data-item={n.id} className="absolute" style={{ left: place.get(n.id)!.x, top: place.get(n.id)!.y, width: W, height: H }}>{box(n, n.id === q.data.ref)}</div>)}</div></div>
    <div className="grid gap-3 @xl:hidden">{([['Filled by', (c: number) => c < 0], ['This', (c: number) => c === 0], ['Used by', (c: number) => c > 0]] as const).map(([name, is]) => { const l = cols.filter((c) => is(c.col)); return l.length > 0 && <section key={name}><h3 className="mb-1 flex items-center gap-1 text-sm text-ink-2">{name === 'Used by' && <ArrowRight className="size-3.5" />}{name}</h3><div className="grid gap-1.5">{l.map(({ n }) => <div key={n.id} data-item={n.id}>{box(n, n.id === q.data.ref)}</div>)}</div></section> })}</div>
  </div>
}
