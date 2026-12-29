'use client'
import { Lifted } from '@/components/ui/lifted'
import { closestCorners, DndContext, KeyboardSensor, PointerSensor, useDroppable, useSensor, useSensors, type DragEndEvent, type DragOverEvent } from '@dnd-kit/core'
import { arrayMove, SortableContext, sortableKeyboardCoordinates, useSortable, verticalListSortingStrategy } from '@dnd-kit/sortable'
import { CSS } from '@dnd-kit/utilities'
import { MoreHorizontal, Plus } from 'lucide-react'
import { useMemo, useState, type ReactNode } from 'react'
import type { Row } from '@/lib/api'
import { cn, compactMoney, iso, money, shortDate } from '@/lib/format'
import { between, probability, stageSummary } from '@/lib/pipeline'
import { Button, IconButton, Menu, UserAvatar } from '@/components/ui'
import { useBase } from '@/components/business'
import type { Closing } from './close-deal'
import { useMoveDeal } from './use-pipeline'

function Card({ deal, stage, base, overlay }: { deal: Row; stage?: Row; base: string; overlay?: boolean }) {
  const late = stage?.kind === 'open' && deal.expected_close && deal.expected_close < iso(new Date())
  return <span className={cn('block rounded-lg border border-line bg-surface p-2.5 text-sm', overlay ? 'shadow-2' : 'hover:border-line-strong')}><span className="line-clamp-2 pr-6 font-medium">{deal.name}</span>{deal._labels?.company_id && <span className="block truncate text-ink-2">{deal._labels.company_id}</span>}<span className="mt-1.5 flex items-center gap-2 text-xs"><b className="text-sm font-semibold">{money(deal.value, deal.currency ?? base, { maximumFractionDigits: 0 })}</b><span className="text-ink-3">{stage?.kind === 'open' && `${probability(deal, stage)}%`}</span>{deal.score != null && <span className="rounded-full border border-line px-1.5 font-medium tabular-nums" title="Score">{deal.score}</span>}<span className={cn('ml-auto', late ? 'font-medium text-danger' : 'text-ink-3')}>{shortDate(deal.expected_close)}{late && <span className="sr-only"> overdue</span>}</span><UserAvatar id={deal.owner_id} size={18} /></span></span>
}
function Sortable({ deal, stage, base, stages, onOpen, onMove, canWrite }: { deal: Row; stage: Row; base: string; stages: Row[]; onOpen: (id: string) => void; onMove: (d: Row, s: Row) => void; canWrite: boolean }) {
  const s = useSortable({ id: deal.id, disabled: !canWrite })
  return <li data-item={deal.id} ref={s.setNodeRef} style={{ transform: CSS.Translate.toString(s.transform), transition: s.transition }} className={cn('group relative', s.isDragging && 'opacity-35')}><button data-action="crm.deal-board.open" type="button" {...s.attributes} {...s.listeners} className="block w-full rounded-lg text-left" onClick={() => onOpen(deal.id)}><Card deal={deal} stage={stage} base={base} /></button>
    {canWrite && <div className="absolute top-1.5 right-1.5"><Menu align="end" trigger={<Button data-action="crm.deal-board.move" variant="ghost" size="icon" aria-label={`Move ${deal.name}`} className="size-6 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 max-sm:opacity-100 data-[state=open]:opacity-100"><MoreHorizontal /></Button>} items={[{ heading: 'Move to' }, ...stages.map((x) => ({ act: 'crm.deal-board.option', label: x.name, checked: x.id === stage.id, onSelect: () => { if (x.id !== stage.id) onMove(deal, x) } }))]} /></div>}</li>
}
function Column({ stage, ids, children, header }: { stage: Row; ids: string[]; children: ReactNode; header: ReactNode }) {
  const d = useDroppable({ id: `stage:${stage.id}` })
  return <section aria-label={stage.name} className="flex h-full w-[278px] shrink-0 flex-col rounded-xl bg-sunken max-sm:w-[82vw]">{header}<SortableContext items={ids} strategy={verticalListSortingStrategy}><ul ref={d.setNodeRef} className={cn('grid min-h-24 flex-1 content-start gap-1.5 overflow-y-auto rounded-b-xl px-1.5 pt-0.5 pb-3', d.isOver && 'bg-active')}>{children}</ul></SortableContext></section>
}
export function DealBoard({ deals, stages, onOpen, onAdd, onClose, canWrite }: { deals: Row[]; stages: Row[]; onOpen: (id: string) => void; onAdd: (stage: string) => void; onClose: (c: Closing) => void; canWrite: boolean }) {
  const base = useBase(); const move = useMoveDeal(); const [drag, setDrag] = useState<{ id: string; cols: Record<string, string[]> } | null>(null)
  // Space lifts and drops, arrows move; Enter stays free to open the deal.
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 6 } }), useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates, keyboardCodes: { start: ['Space'], cancel: ['Escape'], end: ['Space', 'Enter'] } }))
  const byId = useMemo(() => new Map(deals.map((d) => [d.id, d])), [deals])
  const cols = useMemo(() => Object.fromEntries(stages.map((s) => [s.id, deals.filter((d) => d.stage_id === s.id).sort((a, b) => Number(a.position ?? 0) - Number(b.position ?? 0)).map((d) => d.id)])) as Record<string, string[]>, [deals, stages])
  const view = drag?.cols ?? cols; const colOf = (id: string, c: Record<string, string[]>) => (id.startsWith('stage:') ? id.slice(6) : Object.keys(c).find((k) => c[k]!.includes(id)))
  const over = (e: DragOverEvent) => setDrag((d) => { if (!d || !e.over) return d; const a = String(e.active.id), o = String(e.over.id), from = colOf(a, d.cols), to = colOf(o, d.cols); if (!from || !to || from === to || !d.cols[to]) return d; const at = d.cols[to]!.indexOf(o); const dest = [...d.cols[to]!]; dest.splice(at < 0 ? dest.length : at, 0, a); return { ...d, cols: { ...d.cols, [from]: d.cols[from]!.filter((x) => x !== a), [to]: dest } } })
  const commit = (deal: Row, stage: Row, position: number) => { if (stage.id !== deal.stage_id && stage.kind !== 'open') onClose({ deal, stage, position }); else move.mutate({ id: deal.id, stage_id: stage.id, position }) }
  const end = (e: DragEndEvent) => {
    const d = drag; setDrag(null); if (!d || !e.over) return
    const a = String(e.active.id), o = String(e.over.id), to = colOf(a, d.cols), deal = byId.get(a), stage = stages.find((s) => s.id === to); if (!to || !deal || !stage) return
    let list = d.cols[to]!; const oi = list.indexOf(o), ai = list.indexOf(a); if (oi >= 0 && oi !== ai) list = arrayMove(list, ai, oi)
    if (to === deal.stage_id && list.join() === cols[to]!.join()) return
    const i = list.indexOf(a), pos = (x?: string) => (x ? Number(byId.get(x)?.position ?? 0) : null); commit(deal, stage, between(pos(list[i - 1]), pos(list[i + 1])))
  }
  const active = drag && byId.get(drag.id); const top = (stage: string) => { const f = cols[stage]?.[0]; return between(null, f ? Number(byId.get(f)?.position ?? 0) : null) }
  return <DndContext sensors={sensors} collisionDetection={closestCorners} onDragStart={(e) => setDrag({ id: String(e.active.id), cols })} onDragOver={over} onDragEnd={end} onDragCancel={() => setDrag(null)}>
    <div className="flex h-full gap-2.5 overflow-x-auto px-4 pb-4 sm:px-6">{stages.map((s) => { const sum = stageSummary(deals, s), ids = view[s.id] ?? []; return <Column key={s.id} stage={s} ids={ids} header={<header className="px-3 pt-2.5 pb-2"><div className="flex min-h-6 items-center gap-2"><span aria-hidden className="size-2.5 rounded-full" style={{ background: s.color ?? 'var(--ink-3)' }} /><h2 className="truncate text-sm">{s.name}</h2><span className="text-xs text-ink-3">{sum.count}</span>{canWrite && s.kind === 'open' && <IconButton data-action="crm.deal-board.add-deal-to" data-value={s.id} label={`Add deal to ${s.name}`} icon={Plus} className="ml-auto size-6" onClick={() => onAdd(s.id)} />}</div><p className="text-xs text-ink-2" title={money(sum.sum, base)}><b className="font-semibold text-ink">{compactMoney(sum.sum, base)}</b>{s.kind === 'open' && ` · ${compactMoney(sum.weighted, base)} weighted`}</p></header>}>
      {ids.map((id) => { const d = byId.get(id); return d && <Sortable key={id} deal={d} stage={s} stages={stages} base={base} onOpen={onOpen} canWrite={canWrite} onMove={(x, t) => commit(x, t, top(t.id))} /> })}{!ids.length && <li className="px-2 py-6 text-center text-xs text-ink-3">{canWrite ? 'Drop a deal here' : 'No deals'}</li>}</Column> })}</div>
    <Lifted dropAnimation={null}>{active && <Card deal={active} base={base} overlay />}</Lifted></DndContext>
}
