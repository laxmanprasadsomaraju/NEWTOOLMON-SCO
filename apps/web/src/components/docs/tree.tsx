'use client'
import { Lifted } from '@/components/ui/lifted'
import { DndContext, PointerSensor, pointerWithin, useDraggable, useDroppable, useSensor, useSensors, type DragMoveEvent } from '@dnd-kit/core'
import { ChevronRight, FileText, FolderInput, Lock, MoreHorizontal, Plus, Trash2 } from 'lucide-react'
import Link from 'next/link'
import { useParams, useRouter } from 'next/navigation'
import { useEffect, useMemo, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { useCan, useRemove, useSave } from '@/lib/data'
import { cn } from '@/lib/format'
import { buildTree, dropTarget, flatten, isInside, type Drop, type Node } from '@/lib/tree'
import { Icon } from '@/components/icon'
import { Button, Confirm, Dialog, Empty, ErrorState, IconButton, Menu, SearchInput, Select, Skeleton } from '@/components/ui'
import { NewDocDialog, useNewDoc } from './new-doc'
import { useDocTree, type Doc } from './use-doc'

type Over = { id: string; where: Drop } | null
export function DocTree() {
  const q = useDocTree('doc'), docs = useMemo(() => q.data ?? [], [q.data]), id = useParams<{ id?: string }>().id, can = useCan()('work', true), qc = useQueryClient(), save = useSave('docs'), router = useRouter(), del = useRemove('docs'), make = useNewDoc()
  const [find, setFind] = useState(''), [open, setOpen] = useState<Set<string>>(new Set()), [drag, setDrag] = useState<string | null>(null), [over, setOver] = useState<Over>(null), [add, setAdd] = useState(false), [gone, setGone] = useState<Doc | null>(null), [move, setMove] = useState<Doc | null>(null)
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 6 } })); const by = useMemo(() => new Map(docs.map((d) => [d.id, d])), [docs])
  // Reveal the open page however deep it sits.
  useEffect(() => { let p = id ? by.get(id)?.parent_id : null; const up: string[] = []; while (p && !up.includes(p)) { up.push(p); p = by.get(p)?.parent_id }; if (up.length) setOpen((s) => new Set([...s, ...up])) }, [id, by])
  const tree = useMemo(() => buildTree(docs), [docs]), hits = find.trim().toLowerCase(), rows: Node<Doc>[] = hits ? docs.filter((d) => d.title.toLowerCase().includes(hits)).map((row) => ({ row, depth: 0, children: [] })) : flatten(tree, (x) => open.has(x))
  const toggle = (x: string) => setOpen((s) => { const n = new Set(s); if (!n.delete(x)) n.add(x); return n })
  const place = (what: string, to: { parent_id: string | null; position: number }) => { qc.setQueryData<Doc[]>(['docs', 'tree', 'doc'], (o) => o?.map((d) => (d.id === what ? { ...d, ...to } : d)).sort((a, b) => a.position - b.position)); if (to.parent_id) setOpen((s) => new Set(s).add(to.parent_id!)); save.mutate({ id: what, ...to }, { onError: () => q.refetch() }) }
  const hover = (e: DragMoveEvent) => { const r = e.over?.rect, t = e.active.rect.current.translated; if (!r || !t || !e.over) return setOver(null); const y = (t.top + t.height / 2 - r.top) / r.height, x = String(e.over.id); setOver(x === e.active.id || isInside(docs, x, String(e.active.id)) ? null : { id: x, where: y < 0.28 ? 'before' : y > 0.72 && !(open.has(x) && docs.some((d) => d.parent_id === x)) ? 'after' : 'inside' }) }
  return <nav aria-label="Pages" className="flex h-full flex-col"><div className="flex items-center gap-2 px-3 pt-4 pb-2"><h2 className="flex-1 text-lg">Docs</h2>{can && <IconButton data-action="docs.tree.new-page" label="New page" icon={Plus} onClick={() => setAdd(true)} />}</div><div className="px-3 pb-2"><SearchInput data-action="docs.tree.find-a-page" value={find} onChange={setFind} placeholder="Find a page" className="w-full" /></div>
    <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-4">{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : q.isPending ? <div className="grid gap-2 p-1">{Array.from({ length: 6 }, (_, i) => <Skeleton key={i} className="h-6" />)}</div> : !rows.length ? hits ? <p className="px-2 py-3 text-sm text-ink-3">No page is called that.</p> : <Empty className="py-8" title="No pages yet" body="Write down how things work, once." action={can && <Button data-action="docs.tree.doc.new-page" variant="primary" onClick={() => setAdd(true)}>New page</Button>} /> :
      <DndContext sensors={sensors} collisionDetection={pointerWithin} onDragStart={(e) => setDrag(String(e.active.id))} onDragMove={hover} onDragCancel={() => { setDrag(null); setOver(null) }} onDragEnd={() => { if (drag && over) { const to = dropTarget(docs, drag, over.id, over.where); if (to) place(drag, to) } setDrag(null); setOver(null) }}>
        <ul>{rows.map((n) => <TreeRow key={n.row.id} n={n} on={n.row.id === id} open={open.has(n.row.id)} toggle={() => toggle(n.row.id)} can={can && !hits} over={over?.id === n.row.id ? over.where : null} dragging={drag === n.row.id} onAdd={() => { setOpen((s) => new Set(s).add(n.row.id)); make.create({ parent_id: n.row.id }) }} onMove={() => setMove(n.row)} onDelete={() => setGone(n.row)} />)}</ul>
        <Lifted dropAnimation={null}>{drag && <div className="w-fit rounded-md border border-line bg-raised px-2 py-1 text-sm shadow-2">{by.get(drag)?.title || 'Untitled'}</div>}</Lifted></DndContext>}</div>
    <NewDocDialog open={add} onOpenChange={setAdd} /><MoveDialog doc={move} docs={docs} onClose={() => setMove(null)} onMove={place} />
    <Confirm data-action="docs.tree.delete" open={!!gone} onOpenChange={(v) => !v && setGone(null)} title={`Delete “${gone?.title || 'Untitled'}”?`} body={docs.some((d) => d.parent_id === gone?.id) ? 'The pages inside it move to the top level. You can restore it from the trash.' : 'You can restore it from the trash.'} action="Delete page" loading={del.isPending} onConfirm={() => gone && del.mutate(gone.id, { onSuccess: () => { if (gone.id === id) router.push('/docs'); setGone(null) } })} /></nav>
}
function TreeRow({ n, on, open, toggle, can, over, dragging, onAdd, onMove, onDelete }: { n: Node<Doc>; on: boolean; open: boolean; toggle: () => void; can: boolean; over: Drop | null; dragging: boolean; onAdd: () => void; onMove: () => void; onDelete: () => void }) {
  const d = n.row, del = useCan()('work', 'delete'), drop = useDroppable({ id: d.id }), grab = useDraggable({ id: d.id, disabled: !can }); const kids = n.children.length > 0
  return <li data-item={n.row.id} ref={drop.setNodeRef} className={cn('group relative flex h-8 items-center rounded-md pr-1 text-sm hover:bg-hover', on && 'bg-active font-medium', over === 'inside' && 'bg-accent-soft', dragging && 'opacity-40')} style={{ paddingLeft: 4 + n.depth * 14 }}>
    {over && over !== 'inside' && <span aria-hidden className={cn('absolute right-1 left-1 h-0.5 rounded bg-accent', over === 'before' ? '-top-px' : '-bottom-px')} />}
    <button data-action="docs.tree.collapse" aria-label={open ? 'Collapse' : 'Expand'} aria-expanded={open} onClick={toggle} className={cn('grid size-5 shrink-0 place-items-center rounded text-ink-3 hover:bg-hover', !kids && 'invisible')}><ChevronRight className={cn('size-3.5 transition-transform', open && 'rotate-90')} /></button>
    <Link data-action="docs.tree.untitled-private" href={`/docs/${d.id}`} ref={grab.setNodeRef} {...grab.listeners} draggable={false} aria-current={on ? 'page' : undefined} className="flex min-w-0 flex-1 items-center gap-1.5 py-1 select-none">{d.icon ? <Icon name={d.icon} className="size-4 shrink-0 text-ink-2" /> : <FileText className="size-4 shrink-0 text-ink-3" />}<span className="truncate">{d.title || 'Untitled'}</span>{d.visibility === 'private' && <Lock aria-label="Private" className="size-3 shrink-0 text-ink-3" />}</Link>
    {can && <span className="flex opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 max-md:opacity-100"><Menu trigger={<button data-action="docs.tree.options-for" aria-label={`Options for ${d.title || 'Untitled'}`} className="grid size-6 place-items-center rounded text-ink-3 hover:bg-hover hover:text-ink"><MoreHorizontal className="size-4" /></button>} items={[{ act: 'docs.tree.move-to', label: 'Move to', icon: FolderInput, onSelect: onMove }, del && { act: 'docs.tree.row.delete', label: 'Delete', icon: Trash2, danger: true, onSelect: onDelete }]} /><button data-action="docs.tree.add-a-page-inside" aria-label={`Add a page inside ${d.title || 'Untitled'}`} onClick={onAdd} className="grid size-6 place-items-center rounded text-ink-3 hover:bg-hover hover:text-ink"><Plus className="size-4" /></button></span>}</li>
}
/** The keyboard way to do what dragging does. */
function MoveDialog({ doc, docs, onClose, onMove }: { doc: Doc | null; docs: Doc[]; onClose: () => void; onMove: (id: string, to: { parent_id: string | null; position: number }) => void }) {
  const [to, setTo] = useState<string | null>(null); useEffect(() => setTo(doc?.parent_id ?? null), [doc]); const ok = doc ? docs.filter((d) => !isInside(docs, d.id, doc.id)) : []
  const last = Math.max(0, ...docs.filter((d) => (d.parent_id ?? null) === to).map((d) => d.position ?? 0))
  return <Dialog data-action="docs.tree.move" open={!!doc} onOpenChange={(v) => !v && onClose()} title={`Move “${doc?.title || 'Untitled'}”`} size="sm" footer={<><Button data-action="docs.tree.cancel" onClick={onClose}>Cancel</Button><Button data-action="docs.tree.move-here" variant="primary" onClick={() => { if (doc) onMove(doc.id, { parent_id: to, position: last + 1 }); onClose() }}>Move here</Button></>}><Select data-action="docs.tree.inside-page" aria-label="Inside page" value={to ?? ''} onChange={(v) => setTo(v || null)} options={[{ value: '', label: 'Top level' }, ...ok.map((d) => ({ value: d.id, label: d.title || 'Untitled' }))]} /></Dialog>
}
