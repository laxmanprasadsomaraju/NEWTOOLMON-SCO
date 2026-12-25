'use client'
/** Acting on many items at once, and moving items between boards. */
import { useQuery } from '@tanstack/react-query'
import { Archive, Copy, FolderInput, PencilLine, Trash2, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api } from '@/lib/api'
import { isEditable, isEmpty, parseCell } from '@/lib/boards/cells'
import type { BoardFull, Column, Item } from '@/lib/boards/types'
import { Button, Dialog, FormField, IconButton, Input, Menu, Popover, Select, Skeleton } from '@/components/ui'
import { useCan } from '@/lib/data'
import { useBoards } from '@/components/shell'
import { INLINE, PopEditor } from './cell'
import { CellView } from './cell-view'
import { useBoard } from './context'

const PER_ITEM = new Set(['dependency', 'doc', 'vote'])
/** Any column's editor, for a value that isn't on an item yet. */
export function ValueField({ col, value, onChange }: { col: Column; value: unknown; onChange: (v: unknown) => void }) {
  const { names, hoursPerDay } = useBoard(), [open, setOpen] = useState(false), [t, setT] = useState('')
  if (col.type === 'checkbox') return <Select data-action="boards.batch.value" aria-label={col.name} value={value ? 'yes' : value === false ? 'no' : null} options={[{ value: 'yes', label: 'Checked' }, { value: 'no', label: 'Not checked' }]} onChange={(v) => onChange(v === 'yes')} />
  if (INLINE.has(col.type) || col.type === 'rating') { const r = parseCell(col, t, names); return <Input data-action="boards.batch.1-to" aria-label={col.name} aria-invalid={!!t && !r.ok} value={t} placeholder={col.type === 'rating' ? `1 to ${col.settings.max ?? 5}` : 'Value'} onChange={(e) => { setT(e.target.value); const p = parseCell(col, e.target.value, names); onChange(p.ok ? p.value : undefined) }} /> }
  return <Popover open={open} onOpenChange={setOpen} trigger={<button data-action="boards.batch.choose" type="button" aria-label={col.name} className="field flex items-center text-left">{isEmpty(value) ? <span className="text-ink-3">Choose</span> : <CellView col={col} value={value} names />}</button>}><PopEditor col={col} item={{ id: '', name: '' } as Item} value={value ?? null} set={onChange} close={() => setOpen(false)} hoursPerDay={hoursPerDay} /></Popover>
}
export function BatchBar({ items, onClear }: { items: Item[]; onClear: () => void }) {
  const { columns, subColumns, groups, act } = useBoard(), may = useCan(), [set, setSet] = useState(false), [move, setMove] = useState(false), ids = items.map((i) => i.id), sub = items.every((i) => i.parent_id), top = items.every((i) => !i.parent_id)
  if (!items.length) return null
  return <><div role="region" aria-label={`${items.length} selected`} className="no-print fixed bottom-5 left-1/2 z-30 flex max-w-[96vw] -translate-x-1/2 items-center gap-0.5 overflow-x-auto rounded-xl border border-line bg-raised p-1.5 pl-3 shadow-2 animate-in"><span className="pr-2 text-sm font-semibold whitespace-nowrap">{items.length} selected</span>
    {(sub || top) && <Button data-action="boards.batch.set-value" variant="ghost" icon={PencilLine} onClick={() => setSet(true)}>Set value</Button>}{top && <Menu trigger={<Button data-action="boards.batch.move-to" variant="ghost" icon={FolderInput}>Move to</Button>} items={[{ heading: 'Group' }, ...groups.map((g) => ({ act: 'boards.batch.option', label: g.name, onSelect: () => void act.edit(items.filter((i) => i.group_id !== g.id).map((item) => ({ item, patch: { group_id: g.id } })), 'Move').then((ok) => ok && onClear()) })), 'separator', { act: 'boards.batch.another-board', label: 'Another board…', onSelect: () => setMove(true) }]} />}
    <Button data-action="boards.batch.duplicate" variant="ghost" icon={Copy} onClick={() => void act.duplicate(ids).then(onClear)}>Duplicate</Button><Button data-action="boards.batch.archive" variant="ghost" icon={Archive} onClick={() => void act.archive(ids).then((ok) => ok && onClear())}>Archive</Button>{may('work', 'delete') && <Button data-action="boards.batch.delete" variant="ghost" icon={Trash2} className="text-danger" onClick={() => void act.remove(ids).then((ok) => ok && onClear())}>Delete</Button>}<IconButton data-action="boards.batch.clear-selection" label="Clear selection" icon={X} onClick={onClear} /></div>
    {set && <SetValue items={items} columns={sub ? subColumns : columns} onClose={() => setSet(false)} />}{move && <MoveDialog items={items} onClose={() => setMove(false)} onDone={onClear} />}</>
}
function SetValue({ items, columns, onClose }: { items: Item[]; columns: Column[]; onClose: () => void }) {
  const { act } = useBoard(), cols = columns.filter((c) => isEditable(c) && !PER_ITEM.has(c.type)), [key, setKey] = useState<string | undefined>(cols[0]?.key), [v, setV] = useState<unknown>(undefined), [busy, setBusy] = useState(false), col = cols.find((c) => c.key === key)
  const apply = async (value: unknown) => { setBusy(true); const ok = await act.edit(items.map((item) => ({ item, patch: { cells: { [key!]: value ?? null } } })), `Set ${col?.name ?? 'value'}`); setBusy(false); if (ok) onClose() }
  return <Dialog data-action="boards.batch.set-a-value-on" open onOpenChange={onClose} size="sm" title={`Set a value on ${items.length} ${items.length === 1 ? "item" : "items"}`} footer={<><Button data-action="boards.batch.clear-value" onClick={() => void apply(null)}>Clear value</Button><Button data-action="boards.batch.apply" variant="primary" loading={busy} disabled={v === undefined || !col} onClick={() => void apply(v)}>Apply</Button></>}><div className="grid gap-3"><FormField label="Column">{(p) => <Select data-action="boards.batch.column" {...p} value={key} options={cols.map((c) => ({ value: c.key, label: c.name }))} onChange={(k) => { setKey(k ?? undefined); setV(undefined) }} />}</FormField>{col && <FormField label="Value">{() => <ValueField key={key} col={col} value={v} onChange={setV} />}</FormField>}</div></Dialog>
}
export function MoveDialog({ items, onClose, onDone }: { items: Item[]; onClose: () => void; onDone?: () => void }) {
  const { boardId, columns, act } = useBoard(), boards = (useBoards().data ?? []).filter((b) => b.id !== boardId), [to, setTo] = useState<string | null>(null), [group, setGroup] = useState<string | null>(null), [map, setMap] = useState<Record<string, string>>({}), [busy, setBusy] = useState(false)
  const target = useQuery({ queryKey: ['board', to, 'meta'], queryFn: () => api.get<BoardFull>(`/boards/${to}`), enabled: !!to }).data, used = columns.filter((c) => isEditable(c) && items.some((i) => !isEmpty(i.cells[c.key]))), theirs = (target?.columns ?? []).filter((c) => (c.scope ?? 'item') === 'item' && isEditable(c))
  useEffect(() => { if (!target) return; setGroup(target.groups[0]?.id ?? null); setMap(Object.fromEntries(used.flatMap((c) => { const t = theirs.find((x) => x.type === c.type && x.name.toLowerCase() === c.name.toLowerCase()) ; return t ? [[c.key, t.key]] : [] }))) }, [target]) // eslint-disable-line react-hooks/exhaustive-deps
  return <Dialog data-action="boards.batch.move" open onOpenChange={onClose} title={items.length === 1 ? `Move ${items[0]!.name}` : `Move ${items.length} items`} footer={<><Button data-action="boards.batch.cancel" onClick={onClose}>Cancel</Button><Button data-action="boards.batch.move-dialog.move" variant="primary" loading={busy} disabled={!to || !group} onClick={async () => { setBusy(true); const ok = await act.moveToBoard(items.map((i) => i.id), to!, group!, map); setBusy(false); if (ok) { onClose(); onDone?.() } }}>Move</Button></>}><div className="grid gap-3">
    <FormField label="Board">{(p) => <Select data-action="boards.batch.board" {...p} value={to} options={boards.map((b) => ({ value: b.id, label: b.name }))} onChange={setTo} />}</FormField>{to && !target && <Skeleton className="h-20" />}{target && <FormField label="Group">{(p) => <Select data-action="boards.batch.group" {...p} value={group} options={target.groups.map((g) => ({ value: g.id, label: g.name }))} onChange={setGroup} />}</FormField>}
    {target && used.length > 0 && <fieldset><legend className="mb-1.5 text-sm font-medium text-ink-2">Carry values into</legend><div className="grid gap-1.5">{used.map((c) => <div key={c.key} data-item={c.key} className="grid grid-cols-2 items-center gap-2 text-sm"><span className="truncate">{c.name}</span><Select data-action="boards.batch.column-for" clearable aria-label={`Column for ${c.name}`} placeholder="Leave behind" value={map[c.key]} options={theirs.map((t) => ({ value: t.key, label: t.name }))} onChange={(v) => setMap((m) => { const n = { ...m }; if (v) n[c.key] = v; else delete n[c.key]; return n })} /></div>)}</div></fieldset>}</div></Dialog>
}
