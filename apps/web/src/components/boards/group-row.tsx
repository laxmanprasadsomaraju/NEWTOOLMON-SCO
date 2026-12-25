'use client'
import { useDraggable, useDroppable } from '@dnd-kit/core'
import { ArrowDown, ArrowUp, ChevronDown, ChevronsDownUp, ChevronsUpDown, Copy, GripVertical, MoreHorizontal, Palette, Pencil, Plus, SquareCheck, Trash2 } from 'lucide-react'
import { memo, useRef, useState } from 'react'
import { place } from '@/lib/boards/order'
import { footerOf, summarize, totalsOf } from '@/lib/boards/aggregate'
import { seedFor, type Section } from '@/lib/boards/rows'
import type { Column, Item } from '@/lib/boards/types'
import { cn, HUES } from '@/lib/format'
import { Button, Confirm, Dialog, Menu } from '@/components/ui'
import { useBoard } from './context'
import { Swatches } from './option-editor'
import { useSchemaActions } from './schema'
import { SummaryCell } from './summary'
import { FOLDED, TextEdit } from './table-row'

type Common = { s: Section; top: number; total: number; nameW: number }
export const GroupHeader = memo(function GroupHeader({ s, top, total, open, onToggle, onAll, onSelect, onScroll }: Common & { open: boolean; onToggle: () => void; onAll: (open: boolean) => void; onSelect: (items: Item[]) => void; onScroll: (key: string) => void }) {
  const { groups, can, board, shared } = useBoard(), a = useSchemaActions(), g = s.group, [rename, setRename] = useState(false), [dialog, setDialog] = useState<'color' | 'delete' | null>(null), edit = !!g && can.structure && !shared, i = groups.findIndex((x) => x.id === g?.id), subs = s.items.reduce((n, x) => n + x.subitem_count, 0), id = `group:${s.key}`
  const drag = useDraggable({ id, data: { kind: 'group', s }, disabled: !edit }), drop = useDroppable({ id, data: { kind: 'group', s } })
  const move = (to: number) => { const rest = groups.filter((x) => x.id !== g!.id); for (const p of place(rest, [g!.id], to)) void a.updateGroup(p.id, { position: p.position }) }
  return <div data-item={s.key} ref={drop.setNodeRef} role="row" style={{ top, width: total, height: 40 }} className={cn('group/g absolute left-0', drop.isOver && 'bg-accent-soft', drag.isDragging && 'opacity-40')}><div role="gridcell" className="sticky left-0 flex h-full w-fit max-w-[calc(100vw-24px)] items-center gap-1 pl-1">
    {edit ? <button data-action="boards.group-row.drag" data-value={s.key} ref={drag.setNodeRef} {...drag.listeners} tabIndex={-1} aria-label={`Drag ${s.label}`} className="cursor-grab touch-none text-ink-3 opacity-0 group-hover/g:opacity-100"><GripVertical className="size-3.5" /></button> : <span className="w-3.5" />}
    <button data-action="boards.group-row.toggle" data-value={s.key} aria-expanded={open} aria-label={`${open ? 'Collapse' : 'Expand'} ${s.label}`} onClick={onToggle} className="grid size-6 place-items-center rounded hover:bg-hover" style={{ color: `color-mix(in oklab, ${s.color} 70%, var(--ink))` }}><ChevronDown className={cn('size-4 transition-transform', !open && '-rotate-90')} /></button>
    {rename && g ? <span className="w-60"><TextEdit select label="Group name" value={g.name} onDone={(n) => { setRename(false); if (n?.trim() && n.trim() !== g.name) void a.updateGroup(g.id, { name: n.trim() }) }} /></span> : <h3 onDoubleClick={() => edit && setRename(true)} className="truncate text-base" style={{ color: `color-mix(in oklab, ${s.color} 62%, var(--ink))` }}>{s.label}</h3>}
    <span className="pl-1 text-xs whitespace-nowrap text-ink-3">{s.items.length} {s.items.length === 1 ? board.item_name.toLowerCase() : `${board.item_name.toLowerCase()}s`}{subs > 0 && ` · ${subs} ${subs === 1 ? 'subitem' : 'subitems'}`}</span>
    {!shared && <Menu trigger={<Button data-action="boards.group-row.options" data-value={s.key} size="icon" variant="ghost" aria-label={`${s.label} options`} icon={MoreHorizontal} className="opacity-0 group-hover/g:opacity-100 focus-visible:opacity-100 data-[state=open]:opacity-100 max-md:opacity-100" />} items={[
      edit && { act: 'boards.group-row.rename', label: 'Rename', icon: Pencil, onSelect: () => setTimeout(() => setRename(true)) }, edit && { act: 'boards.group-row.colour', label: 'Colour', icon: Palette, onSelect: () => setDialog('color') }, { act: 'boards.group-row.select-all', label: 'Select all', icon: SquareCheck, disabled: !s.items.length, onSelect: () => onSelect(s.items) }, { act: 'boards.group-row.collapse-all-groups', label: 'Collapse all groups', icon: ChevronsDownUp, onSelect: () => onAll(false) }, { act: 'boards.group-row.expand-all-groups', label: 'Expand all groups', icon: ChevronsUpDown, onSelect: () => onAll(true) },
      ...(edit ? ['separator' as const, { act: 'boards.group-row.move-up', label: 'Move up', icon: ArrowUp, disabled: i <= 0, onSelect: () => move(i - 1) }, { act: 'boards.group-row.move-down', label: 'Move down', icon: ArrowDown, disabled: i >= groups.length - 1, onSelect: () => move(i + 1) }, { act: 'boards.group-row.duplicate', label: 'Duplicate', icon: Copy, onSelect: () => void a.duplicateGroup(g!.id) }, { act: 'boards.group-row.add-group-below', label: 'Add group below', icon: Plus, onSelect: async () => { const n = await a.addGroup({ name: 'New group', color: HUES[groups.length % HUES.length], position: place(groups, ['new'], i + 1)[0]!.position }); if (n) onScroll(n.id) } }, 'separator' as const, { act: 'boards.group-row.delete', label: 'Delete', icon: Trash2, danger: true, disabled: groups.length < 2, onSelect: () => setDialog('delete') }] : []),
    ]} />}</div>
    {dialog === 'color' && g && <Dialog data-action="boards.group-row.colour-of" open onOpenChange={() => setDialog(null)} title={`Colour of ${g.name}`} size="sm"><Swatches value={g.color} onPick={(color) => void a.updateGroup(g.id, { color })} /></Dialog>}
    <Confirm data-action="boards.group-row.header.delete" open={dialog === 'delete'} onOpenChange={() => setDialog(null)} title={`Delete ${s.label}?`} body={s.items.length ? `Its ${s.items.length} items go to the trash with it. You can undo this.` : 'The group is empty.'} action="Delete group" onConfirm={() => { setDialog(null); void a.deleteGroup(g!) }} /></div>
})
/** What a column adds up to. Those who may change the table choose how, right here. */
function Total({ col, items }: { col: Column; items: Item[] }) {
  const { can, shared } = useBoard(), a = useSchemaActions(), ways = totalsOf(col), none = !summarize(col, items)
  if (!can.structure || shared || !ways.length) return <SummaryCell col={col} items={items} />
  return <Menu align="end" trigger={<button type="button" data-action="boards.group-row.total" data-value={col.id} aria-label={`Total of ${col.name}`} className={cn('flex h-7 w-full items-center justify-center rounded px-1 hover:bg-hover data-[state=open]:bg-hover', none && 'text-xs text-ink-3 opacity-0 group-hover/t:opacity-100 focus-visible:opacity-100 data-[state=open]:opacity-100 max-md:opacity-100')}>{none ? 'Add calculation' : <SummaryCell col={col} items={items} />}</button>} items={ways.map(([k, label]) => ({ act: 'boards.group-row.total-kind', label, checked: footerOf(col) === k, onSelect: () => void a.updateColumn(col.id, { settings: { ...col.settings, footer: k } }) }))} />
}
export const FooterRow = memo(function FooterRow({ s, top, total, nameW, cols, widths, pinned }: Common & { cols: Column[]; widths: number[]; pinned: number }) {
  return <div role="row" data-item={s.key} aria-label={`${s.label} totals`} style={{ top, width: total, height: 34 }} className="group/t absolute left-0 flex"><div role="gridcell" style={{ width: nameW }} className="sticky left-0 z-10 shrink-0 bg-bg" />{cols.map((c, i) => <div role="gridcell" key={c.id} style={{ width: widths[i], left: i < pinned ? nameW + widths.slice(0, i).reduce((a, w) => a + w, 0) : undefined }} className={cn('flex shrink-0 items-center justify-center overflow-hidden px-1.5', i < pinned && 'sticky z-10 bg-bg')}>{widths[i]! > FOLDED && <Total col={c} items={s.items} />}</div>)}</div>
})
/** Type a name and press Enter; paste several lines to add several items. */
export function AddRow({ s, top, total, nameW, by, parent, h, onLeave }: Common & { by?: Column; parent?: Item; h: number; onLeave: () => void }) {
  const { act, board } = useBoard(), [t, setT] = useState(''), ref = useRef<HTMLInputElement>(null), drop = useDroppable({ id: `add:${s.key}:${parent?.id ?? ''}`, data: { kind: 'add', s }, disabled: !!parent }), noun = parent ? 'subitem' : board.item_name.toLowerCase()
  const add = async (names: string[]) => { for (const name of names) await act.create({ name, ...(parent ? { parent_id: parent.id } : seedFor(s, by)) }) }
  const commit = () => { const n = t.trim(); if (n) { setT(''); void add([n]) } }
  return <div ref={drop.setNodeRef} role="row" style={{ top, width: total, height: h }} className={cn('absolute left-0', drop.isOver && 'bg-accent-soft')}><div role="gridcell" style={{ width: nameW }} className={cn('sticky left-0 flex h-full items-center border-b border-line bg-surface', parent && 'pl-4')}><span aria-hidden className="h-full w-1 shrink-0" style={{ background: s.color, opacity: 0.4 }} /><Plus className="mr-1 ml-9 size-3.5 shrink-0 text-ink-3" /><input data-action="boards.group-row.add-to" data-value={s.key} ref={ref} data-add={s.key} aria-label={`Add ${noun} to ${parent?.name ?? s.label}`} placeholder={`Add ${noun}`} value={t} onChange={(e) => setT(e.target.value)} onBlur={commit} onPaste={(e) => { const l = e.clipboardData.getData('text/plain').split(/\r?\n/).map((x) => x.split('\t')[0]!.trim()).filter(Boolean); if (l.length > 1) { e.preventDefault(); setT(''); void add(l.slice(0, 200)) } }} onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Enter') { e.preventDefault(); commit() } if (e.key === 'Escape') { setT(''); onLeave() } }} className="h-full min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-ink-3" /></div></div>
}
