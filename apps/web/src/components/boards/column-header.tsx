'use client'
import { useDraggable, useDroppable } from '@dnd-kit/core'
import { ArrowDown, ArrowUp, ChevronDown, Copy, EyeOff, Filter, Group, Info, Lock, Pencil, Plus, Repeat2, Settings2, Trash2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { GROUPABLE } from '@/lib/boards/cells'
import { asGroup, kids, newCond, mkGroup, joiner } from '@/lib/boards/filters'
import type { Column, ColumnTypeInfo } from '@/lib/boards/types'
import { cn } from '@/lib/format'
import { Button, Confirm, Dialog, Input, Menu, Tip } from '@/components/ui'
import { effectWords } from '@/lib/model'
import { columnEffect, ColumnDialog, Touches, TypeGrid } from './column-form'
import { useBoard } from './context'
import { useSchemaActions } from './schema'
import type { ViewState } from './view-state'

/** Drag handle on a header's right edge. Arrow keys resize too. */
export function Resizer({ width, onLive, onEnd, label, min = 64 }: { width: number; onLive: (w: number) => void; onEnd: (w: number) => void; label: string; min?: number }) {
  const from = useRef<{ x: number; w: number } | null>(null), at = (e: React.PointerEvent) => Math.round(Math.max(min, Math.min(900, from.current!.w + e.clientX - from.current!.x)))
  return <span role="separator" aria-orientation="vertical" aria-label={label} aria-valuenow={width} aria-valuemin={min} aria-valuemax={900} tabIndex={0} onPointerDown={(e) => { e.preventDefault(); e.stopPropagation(); e.currentTarget.setPointerCapture(e.pointerId); from.current = { x: e.clientX, w: width } }} onPointerMove={(e) => { if (from.current) onLive(at(e)) }} onPointerUp={(e) => { if (from.current) { onEnd(at(e)); from.current = null } }} onPointerCancel={() => { from.current = null; onLive(width) }} onKeyDown={(e) => { const d = { ArrowLeft: -10, ArrowRight: 10 }[e.key]; if (d) { e.preventDefault(); e.stopPropagation(); onEnd(Math.max(min, width + d)) } }} className="absolute inset-y-0 right-0 z-10 w-2 cursor-col-resize touch-none after:absolute after:inset-y-1.5 after:right-0 after:w-0.5 after:rounded hover:after:bg-accent focus-visible:after:bg-accent" />
}
export function ColumnHeader({ col, width, onLive, v, sub }: { col: Column; width: number; onLive: (w: number | null) => void; v: ViewState; sub?: boolean }) {
  const { can, shared } = useBoard(), a = useSchemaActions(), [rename, setRename] = useState<string | null>(null), [dialog, setDialog] = useState<'settings' | 'type' | 'delete' | 'after' | null>(null), sort = v.s.sort?.find((s) => s.field === col.key), id = `col:${col.id}`
  const drag = useDraggable({ id, data: { kind: 'column', col }, disabled: shared || sub || rename !== null }), drop = useDroppable({ id, data: { kind: 'column', col }, disabled: sub })
  const save = () => { const n = rename?.trim(); if (n && n !== col.name) void a.updateColumn(col.id, { name: n }); setRename(null) }, order = (desc: boolean) => v.set({ sort: [{ field: col.key, desc }] })
  return <div data-item={col.id} ref={drop.setNodeRef} role="columnheader" aria-sort={sort ? (sort.desc ? 'descending' : 'ascending') : undefined} style={{ width }} className={cn('group/h relative flex shrink-0 items-center border-r border-line text-xs font-medium text-ink-2', drag.isDragging && 'opacity-40', drop.isOver && drop.active?.data.current?.kind === 'column' && 'bg-accent-soft')}>
    {rename !== null ? <Input data-action="boards.column-header.column-name" autoFocus aria-label="Column name" value={rename} onFocus={(e) => e.target.select()} onChange={(e) => setRename(e.target.value)} onBlur={save} onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') save(); if (e.key === 'Escape') setRename(null) }} className="mx-1 h-7 px-1.5 text-xs" /> : <>
      <div ref={drag.setNodeRef} {...drag.listeners} onDoubleClick={() => can.structure && setRename(col.name)} className={cn('flex min-w-0 flex-1 items-center justify-center gap-1 px-2 select-none', !shared && !sub && 'cursor-grab')}><span className="truncate" title={col.name}>{col.name}</span>{col.required && <span className="text-danger" title="Required">*</span>}{col.locked && <Lock className="size-3 shrink-0" aria-label="Restricted" />}{col.description && <Tip label={col.description}><Info className="size-3 shrink-0 text-ink-3" aria-label={col.description} /></Tip>}{sort && (sort.desc ? <ArrowDown className="size-3 shrink-0 text-accent" /> : <ArrowUp className="size-3 shrink-0 text-accent" />)}</div>
      {!shared && <Menu align="end" trigger={<button data-action="boards.column-header.options" data-value={col.id} aria-label={`${col.name} options`} className="mr-1.5 grid size-5 shrink-0 place-items-center rounded opacity-0 group-hover/h:opacity-100 hover:bg-hover focus-visible:opacity-100 data-[state=open]:opacity-100 max-md:opacity-100"><ChevronDown className="size-3.5" /></button>} items={[
        !sub && col.type !== 'button' && { act: 'boards.column-header.sort-ascending', label: 'Sort ascending', icon: ArrowUp, checked: sort && !sort.desc, onSelect: () => order(false) }, !sub && col.type !== 'button' && { act: 'boards.column-header.sort-descending', label: 'Sort descending', icon: ArrowDown, checked: sort?.desc, onSelect: () => order(true) },
        !sub && col.type !== 'button' && { act: 'boards.column-header.filter-by-this', label: 'Filter by this', icon: Filter, onSelect: () => { const g = asGroup(v.s.filter); v.set({ filter: mkGroup(joiner(g), [...kids(g), newCond(col)]) }) } }, !sub && GROUPABLE.has(col.type) && { act: 'boards.column-header.group-by-this', label: 'Group by this', icon: Group, onSelect: () => v.set({ group_by: col.key }) }, !sub && { act: 'boards.column-header.hide-in-this-view', label: 'Hide in this view', icon: EyeOff, onSelect: () => v.keep({ hidden_columns: [...v.hidden, col.key] }) },
        ...(can.structure ? ['separator' as const, { act: 'boards.column-header.rename', label: 'Rename', icon: Pencil, onSelect: () => setRename(col.name) }, { act: 'boards.column-header.settings', label: 'Settings', icon: Settings2, onSelect: () => setDialog('settings') }, { act: 'boards.column-header.change-type', label: 'Change type', icon: Repeat2, onSelect: () => setDialog('type') }, { act: 'boards.column-header.duplicate', label: 'Duplicate', icon: Copy, onSelect: () => void a.duplicateColumn(col.id) }, { act: 'boards.column-header.add-column-to-the-right', label: 'Add column to the right', icon: Plus, onSelect: () => setDialog('after') }, 'separator' as const, { act: 'boards.column-header.delete', label: 'Delete', icon: Trash2, danger: true, onSelect: () => setDialog('delete') }] : []),
      ]} />}</>}
    {!shared && <Resizer width={width} label={`${col.name} width`} onLive={onLive} onEnd={(w) => { onLive(null); if (can.structure) void a.updateColumn(col.id, { width: w }) ; else onLive(w) }} />}
    {dialog === 'settings' && <ColumnDialog col={col} onClose={() => setDialog(null)} />}
    {dialog === 'type' && <ChangeType col={col} onClose={() => setDialog(null)} />}
    {dialog === 'after' && <AddAfter col={col} onClose={() => setDialog(null)} />}
    <Confirm data-action="boards.column-header.delete-2" open={dialog === 'delete'} onOpenChange={() => setDialog(null)} title={`Delete ${col.name}?`} body={<Loses col={col} />} action="Delete column" onConfirm={() => { setDialog(null); void a.deleteColumn(col) }} />
  </div>
}
/** Says what a new type does to the values before it does it. */
function ChangeType({ col, onClose }: { col: Column; onClose: () => void }) {
  const a = useSchemaActions(), [ask, setAsk] = useState<{ t: ColumnTypeInfo; list: string[] } | null>(null), [busy, setBusy] = useState(false), go = (t: ColumnTypeInfo) => { onClose(); void a.updateColumn(col.id, { type: t.type, settings: t.default_settings ?? {} }) }
  const pick = async (t: ColumnTypeInfo) => { if (busy) return; setBusy(true); const p = await columnEffect(col.id, { type: t.type, settings: t.default_settings ?? {} }).catch(() => null), e = p && effectWords(p.effect); setBusy(false); if (e?.loud.length) setAsk({ t, list: [...e.loud, ...e.calm, ...p!.used_by.map((u) => `${u.kind} “${u.name}”${u.board ? ` on ${u.board}` : ''} reads it`)] }); else go(t) }
  return <Dialog data-action="boards.column-header.change-type-of" open onOpenChange={onClose} title={ask ? `Change ${col.name} to ${ask.t.label.toLowerCase()}?` : `Change type of ${col.name}`} description={ask ? undefined : 'Values that fit the new type are converted. You see first if any would be lost.'} footer={ask ? <><Button data-action="boards.column-header.type-back" onClick={() => setAsk(null)}>Choose another</Button><Button data-action="boards.column-header.type-anyway" variant="danger" onClick={() => go(ask.t)}>Change it anyway</Button></> : undefined}>{ask ? <Touches list={ask.list} /> : <TypeGrid only={(t) => t.type !== col.type && !t.readonly} onPick={(t) => void pick(t)} />}</Dialog>
}
function Loses({ col }: { col: Column }) {
  const [p, setP] = useState<Awaited<ReturnType<typeof columnEffect>> | null>(null); useEffect(() => { let on = true; void columnEffect(col.id, { delete: true }).then((r) => on && setP(r)).catch(() => {}); return () => { on = false } }, [col.id])
  return <>{p?.filled ? `Its values disappear from ${p.filled} ${p.filled === 1 ? 'item' : 'items'}.` : 'Its values disappear from every item.'} You can undo this or restore it from the trash.{!!p?.used_by.length && <span className="mt-2 block">Used by {p.used_by.map((u) => `${u.kind} “${u.name}”${u.board ? ` on ${u.board}` : ''}`).join(', ')}.</span>}</>
}
function AddAfter({ col, onClose }: { col: Column; onClose: () => void }) { const { addColumn } = useSchemaActions(); return <Dialog data-action="boards.column-header.add-a-column-after" open onOpenChange={onClose} title={`Add a column after ${col.name}`}><TypeGrid onPick={(t) => { onClose(); void addColumn({ name: t.label, type: t.type, settings: t.default_settings ?? {}, scope: col.scope, after: col.id }) }} /></Dialog> }
