'use client'
import { Trash2 } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useMemo, useState } from 'react'
import { api } from '@/lib/api'
import { onMap, type CLink, type CTable, type Whole } from '@/lib/context'
import { useAction, useCan } from '@/lib/data'
import { useOntology } from '@/lib/model'
import type { Row } from '@/lib/api'
import type { LinkType } from '@/lib/ontology'
import { Button, Checkbox, Dialog, Empty, IconButton, SearchInput } from '@/components/ui'
import { GraphView } from '@/components/ontology/graph-view'
import { BetweenDialog, LinkDialog as TypeLink } from '@/components/ontology/link-dialog'
import { LinkDialog } from './outside'

const HUE = { business: '#2f7de1', type: '#5b5bd6', board: '#1a97a6', outside: '#c2571a' }
/** Our tables and those of other systems in one picture. Links between them are drawn, looked at and removed in it. */
export function ContextMap({ d, onOpen }: { d: Whole; onOpen: (ref: string) => void }) {
  const router = useRouter(), [q, setQ] = useState(''), [all, setAll] = useState(false), [sel, setSel] = useState<string | null>(null), [pair, setPair] = useState<[string, string] | null>(null), [link, setLink] = useState<{ a: string; b: string; row?: LinkType } | null>(null)
  const kinds = useOntology().data, can = useCan()('ontology', true) && d.can_edit, m = useMemo(() => onMap(d, q, all, sel), [d, q, all, sel]), of = (ref: string) => d.tables.find((t) => t.ref === ref), kind = (ref: string) => kinds?.objects.find((o) => (o.source === 'custom' ? `type:${o.key}` : o.source) === ref)?.key
  const close = () => { setPair(null); setLink(null) }, A = link && of(link.a), B = link && of(link.b), far = !!A && !!B && (A.kind === 'outside' || B.kind === 'outside'), ka = link && kind(link.a), kb = link && kind(link.b), pa = pair && kind(pair[0]), pb = pair && kind(pair[1]), board = A?.kind === 'board' ? A : B?.kind === 'board' ? B : null
  return <div className="grid grid-cols-1 gap-3"><div className="flex flex-wrap items-center gap-3"><SearchInput data-action="context.map.find" value={q} onChange={setQ} placeholder="Find a table" /><label className="flex items-center gap-2 text-sm"><Checkbox data-action="context.map.all" checked={all} onChange={setAll} label="Also empty tables" />Also empty tables</label>{sel && of(sel) && <Button data-action="context.map.open" className="ml-auto" onClick={() => onOpen(sel)}>Open {of(sel)!.name}</Button>}</div>
    <div className="h-[calc(100dvh-20rem)] min-h-96">{m.nodes.length ? <GraphView label="Tables and how they belong together" nodes={m.nodes.map((t) => ({ id: t.ref, title: t.name, sub: t.kind === 'outside' ? t.place : t.kind === 'board' ? 'Board' : undefined, color: HUE[t.kind], icon: t.kind === 'outside' ? 'database' : 'table', mark: t.kind === 'outside' }))} edges={m.edges} selected={sel} onSelect={setSel} onOpen={onOpen} onConnect={can ? (a, b) => setLink({ a, b }) : undefined} onEdge={(a, b) => setPair([a, b])} /> : <Empty title="Nothing to draw" body="No table goes by that name." />}</div>
    {pair && !link && (pa && pb ? <BetweenDialog a={pa} b={pb} all={kinds!} can={can} onAdd={() => setLink({ a: pair[0], b: pair[1] })} onEdit={(row) => setLink({ a: pair[0], b: pair[1], row })} onClose={close} /> : <Between a={of(pair[0])!} b={of(pair[1])!} links={d.links.filter((l) => (l.from === pair[0] && l.to === pair[1]) || (l.from === pair[1] && l.to === pair[0]))} can={can} onAdd={() => setLink({ a: pair[0], b: pair[1] })} onClose={close} />)}
    {link && A && B && (far ? <LinkDialog t={A} to={B.ref} tables={d.tables} onClose={close} /> : ka && kb && kinds ? <TypeLink row={link.row ? ({ id: link.row.key, ...link.row, from_type: link.row.from, to_type: link.row.to } as unknown as Row) : null} start={{ from: ka, to: kb }} all={kinds} onClose={close} />
      : <Dialog data-action="context.map.column" open onOpenChange={close} title={`${A.name} and ${B.name}`} footer={board && <Button data-action="context.map.board" variant="primary" onClick={() => router.push(board.url)}>Open {board.name}</Button>}><p className="text-sm">{board ? `${board.name} is a board. Give it a column that links to the other table, and the link appears here.` : 'These two can’t be connected here.'}</p></Dialog>)}
  </div>
}
function Between({ a, b, links, can, onAdd, onClose }: { a: CTable; b: CTable; links: CLink[]; can: boolean; onAdd: () => void; onClose: () => void }) {
  const cut = useAction((id: string) => api.del(`/context/links/${id}`), ['context']), far = a.kind === 'outside' || b.kind === 'outside', name = (ref: string) => (ref === a.ref ? a.name : b.name)
  return <Dialog data-action="context.map.between" open onOpenChange={onClose} title={`${a.name} and ${b.name}`} footer={can && far && <Button data-action="context.map.add" onClick={onAdd}>Add another link</Button>}><ul className="divide-y divide-line text-sm">{links.map((l, i) => <li key={l.id ?? i} data-item={l.id ?? l.field} className="flex min-h-11 items-center gap-2 py-2"><div className="min-w-0 flex-1"><p>{l.same ? <>{name(l.from)} and {name(l.to)} are the same things</> : <><span className="font-medium">{name(l.from)}</span> {l.name} <span className="font-medium">{name(l.to)}</span></>}</p>{(l.on?.length || !l.id) && <p className="text-xs text-ink-3">{l.on?.length ? l.on.map((o) => `${o.from} equals ${o.to}`).join(', ') : 'From a field of the table. Change it there.'}</p>}</div>{can && l.id && <IconButton data-action="context.map.unlink" label={`Remove the link ${l.name}`} icon={Trash2} loading={cut.isPending && cut.variables === l.id} onClick={() => cut.mutate(l.id!, { onSuccess: () => links.length < 2 && onClose() })} />}</li>)}</ul>{links.some((l) => l.id) && can && <p className="mt-2 text-xs text-ink-3">The history can bring a removed link back.</p>}</Dialog>
}
