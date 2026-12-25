'use client'
import { useDraggable, useDroppable } from '@dnd-kit/core'
import { ChevronRight, CornerDownRight, GripVertical, MessageSquare, MessageSquarePlus, MoreHorizontal } from 'lucide-react'
import { memo, useEffect, useRef, useState } from 'react'
import type { CellRow } from '@/lib/boards/rows'
import type { Column, Item } from '@/lib/boards/types'
import { cn } from '@/lib/format'
import { Checkbox, Input } from '@/components/ui'
import { Cell } from './cell'
import { useBoard } from './context'
import { togglePick, useCellFlags, useGrid, usePicked } from './grid-store'

/** Width of a column folded to a sliver. */
export const FOLDED = 28
export type EndEdit = (move?: 'down' | 'right' | 'left') => void
export type RowProps = { row: CellRow; top: number; h: number; cols: Column[]; widths: number[]; nameW: number; total: number; index: number; done: boolean; canDrag: boolean; color?: string; cells?: Record<string, string>; endEdit: EndEdit; onToggle: (id: string) => void; onMenu: (e: React.MouseEvent, item: Item) => void; tall: boolean; pinned: number }

export const ItemRow = memo(function ItemRow({ row, top, h, cols, widths, nameW, total, index, done, canDrag, color, cells, endEdit, onToggle, onMenu, tall, pinned }: RowProps) {
  const { item } = row, sub = row.t === 'sub', picked = usePicked(item.id), grid = useGrid(), { openItem, shared, can } = useBoard(), tmp = item.id.startsWith('tmp-')
  const drag = useDraggable({ id: `row:${row.key}`, data: { kind: 'row', row }, disabled: !canDrag || tmp }), drop = useDroppable({ id: `row:${row.key}`, data: { kind: 'row', row } })
  const bg = picked ? 'var(--accent-soft)' : color ? `color-mix(in oklab, ${color} 13%, var(--surface))` : 'var(--surface)'
  return <div data-item={item.id} ref={drop.setNodeRef} role="row" aria-rowindex={index + 2} aria-selected={picked} aria-level={sub ? 2 : 1} onContextMenu={(e) => onMenu(e, item)} style={{ top, height: h, width: total, background: bg }} className={cn('group/r absolute left-0 flex border-b border-line', tmp && 'opacity-60', drag.isDragging && 'opacity-40')}>
    <div style={{ width: nameW, background: bg }} className="sticky left-0 z-10 flex shrink-0 items-center border-r border-line">
      <span aria-hidden className="h-full w-1 shrink-0" style={{ background: row.s.color, opacity: sub ? 0.35 : 1 }} />
      {can.items && !shared ? <span className={cn('flex w-10 shrink-0 items-center justify-end gap-0.5 pr-1.5', sub && 'ml-4')}>{canDrag && <button data-action="boards.table-row.drag" ref={drag.setNodeRef} {...drag.listeners} tabIndex={-1} aria-label={`Drag ${item.name}`} className="cursor-grab touch-none text-ink-3 opacity-0 group-hover/r:opacity-100 max-md:hidden"><GripVertical className="size-3.5" /></button>}<Checkbox data-action="boards.table-row.select" label={`Select ${item.name}`} checked={picked} onChange={(v) => togglePick(grid, [item.id], v)} className={cn(!picked && 'opacity-40 group-hover/r:opacity-100 focus-visible:opacity-100')} /></span> : <span className={sub ? 'w-6' : 'w-2'} />}
      {!sub && (item.subitem_count > 0 || row.open) ? <button data-action="boards.table-row.hide-subitems" tabIndex={-1} aria-label={row.open ? 'Hide subitems' : `Show ${item.subitem_count} subitems`} aria-expanded={row.open} onClick={() => onToggle(item.id)} className="grid size-5 shrink-0 place-items-center rounded text-ink-3 hover:bg-hover"><ChevronRight className={cn('size-3.5 transition-transform', row.open && 'rotate-90')} /></button> : sub ? <CornerDownRight aria-hidden className="size-3.5 shrink-0 text-ink-3" /> : <span className="w-5 shrink-0" />}
      <NameCell row={row} endEdit={endEdit} done={done} tall={tall} />
      {!sub && item.subitem_count > 0 && <span className="shrink-0 pr-1 text-2xs text-ink-3">{item.subitem_count}</span>}
      {!tmp && !shared && <button data-action="boards.table-row.more" data-value={item.id} tabIndex={-1} aria-label={`${item.name} options`} onClick={(e) => onMenu(e, item)} className="grid size-6 shrink-0 place-items-center rounded text-ink-3 opacity-0 group-hover/r:opacity-100 hover:bg-hover hover:text-ink max-md:hidden"><MoreHorizontal className="size-3.5" /></button>}
      {!tmp && <button data-action="boards.table-row.open" tabIndex={-1} title={item.update_count ? 'Read the updates' : 'Open and write an update'} aria-label={`Open ${item.name}`} onClick={() => openItem(item.id)} className={cn('mr-1 flex h-6 shrink-0 items-center gap-1 rounded px-1.5 text-xs text-ink-3 hover:bg-hover hover:text-ink', !item.update_count && 'opacity-0 group-hover/r:opacity-100 max-md:opacity-100', item.update_count > 0 && 'font-medium text-accent')}>{item.update_count > 0 ? <><MessageSquare className="size-3.5" />{item.update_count}</> : <MessageSquarePlus className="size-3.5" />}</button>}
    </div>
    {cols.map((c, i) => <GridCell key={c.id} left={i < pinned ? nameW + widths.slice(0, i).reduce((a, w) => a + w, 0) : undefined} bg={bg} row={row} col={c} at={i + 1} width={widths[i]!} endEdit={endEdit} done={done} tint={cells?.[c.key]} tall={tall} />)}
  </div>
})
const NameCell = memo(function NameCell({ row, endEdit, done, tall }: { row: CellRow; endEdit: EndEdit; done: boolean; tall: boolean }) {
  const f = useCellFlags(row.key, 0), grid = useGrid(), { act } = useBoard(), { item } = row, initial = f & 4 ? grid.getState().edit?.initial : undefined
  return <div data-action="boards.table-row.name" data-field="name" role="gridcell" id={`${row.key}#0`} data-row={row.key} data-col={0} className={cn('relative flex h-full min-w-0 flex-1 cursor-default items-center px-1.5', f & 2 && 'bg-accent-soft', f & 1 && 'ring-2 ring-accent ring-inset')}>
    {f & 4 ? <TextEdit value={initial ?? item.name} select={initial === undefined} label="Name" onDone={(v, move) => { const n = v?.trim(); if (n && n !== item.name) void act.edit([{ item, patch: { name: n } }], 'Rename'); endEdit(move) }} /> : <span className={cn(tall ? 'line-clamp-2' : 'truncate', 'text-sm font-medium', done && 'text-ink-2')} title={item.name}>{item.name}</span>}</div>
})
export function TextEdit({ value, select, label, onDone, className }: { value: string; select?: boolean; label: string; onDone: (v: string | undefined, move?: 'down' | 'right' | 'left') => void; className?: string }) {
  const [t, setT] = useState(value), ref = useRef<HTMLInputElement>(null), over = useRef(false), end = (v: string | undefined, m?: 'down' | 'right' | 'left') => { if (over.current) return; over.current = true; onDone(v, m) }
  useEffect(() => { ref.current?.focus(); if (select) ref.current?.select() }, [select])
  return <Input data-action="boards.table-row.set-t" ref={ref} aria-label={label} value={t} onChange={(e) => setT(e.target.value)} onBlur={() => end(t)} onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') { e.preventDefault(); end(t, 'down') } else if (e.key === 'Tab') { e.preventDefault(); end(t, e.shiftKey ? 'left' : 'right') } else if (e.key === 'Escape') { e.preventDefault(); end(undefined) } }} className={cn('h-7 px-1.5 text-sm font-medium', className)} />
}
const GridCell = memo(function GridCell({ row, col, at, width, endEdit, done, tint, tall, left, bg }: { left?: number; bg?: string; row: CellRow; col: Column; at: number; width: number; endEdit: EndEdit; done: boolean; tint?: string; tall: boolean }) {
  const f = useCellFlags(row.key, at), grid = useGrid()
  return <div data-action="boards.table-row.cell" data-field={col.key} role="gridcell" id={`${row.key}#${at}`} data-row={row.key} data-col={at} style={{ width, left, background: tint ? `color-mix(in oklab, ${tint} 24%, var(--surface))` : left !== undefined ? bg : undefined }} className={cn('flex shrink-0 cursor-default items-center overflow-hidden border-r border-line', left === undefined ? 'relative' : 'sticky z-[5]', f & 2 && 'bg-accent-soft', f & 1 && (left === undefined ? 'z-[1]' : 'z-[6]'), f & 1 && 'ring-2 ring-accent ring-inset')}>
    {width > FOLDED && <Cell variant="grid" col={col} item={row.item} editing={!!(f & 4)} initial={f & 4 ? grid.getState().edit?.initial : undefined} onEditing={(v, move) => { if (!v) endEdit(move) }} done={done} tall={tall} />}{!!(f & 1) && <span aria-hidden className="pointer-events-none absolute inset-0 ring-2 ring-accent ring-inset" />}</div>
})
