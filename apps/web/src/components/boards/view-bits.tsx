'use client'
/** Pieces every non-table view needs: item cards, column choosers, empty states. */
import { MessageSquare, Paperclip, Plus, SquareCheck, Table2 } from 'lucide-react'
import { useQuery } from '@tanstack/react-query'
import { memo, useState, type ReactNode } from 'react'
import { api } from '@/lib/api'
import { isDone, isEmpty, valueOf } from '@/lib/boards/cells'
import type { Column, ColumnType, Item } from '@/lib/boards/types'
import { cn } from '@/lib/format'
import { Button, Empty, Input, Popover, Select } from '@/components/ui'
import { Cell } from './cell'
import { CellView } from './cell-view'
import { Tick } from './column-form'
import { useBoard, useColumnTypes } from './context'
import { useSchemaActions } from './schema'
import type { ViewState } from './view-state'

export type ViewProps = { v: ViewState; items: Item[]; by?: Column }
export const itemsLabel = (n: number, one: string) => `${n} ${n === 1 ? one.toLowerCase() : `${one.toLowerCase()}s`}`
/** Labelled column select for view toolbars. */
export function ColumnPick({ label, value, columns, onChange, none }: { label: string; value?: string; columns: Column[]; onChange: (k: string | undefined) => void; none?: string }) {
  return <label data-field={label.toLowerCase().replace(/\W+/g, "-")} className="flex items-center gap-1.5 text-sm text-ink-2"><span className="whitespace-nowrap">{label}</span><Select data-action="boards.view-bits.value" aria-label={label} className="h-7.5 w-36 text-sm" value={value ?? (none ? '' : undefined)} options={[...(none ? [{ value: '', label: none }] : []), ...columns.map((c) => ({ value: c.key, label: c.name }))]} onChange={(k) => onChange(k || undefined)} /></label>
}
/** A view that needs a column the board doesn't have offers to add it. */
export function NeedsColumn({ type, title, body }: { type: ColumnType; title: string; body: string }) {
  const { can, shared } = useBoard(), { addColumn } = useSchemaActions(), types = useColumnTypes(!shared).data, t = types?.find((x) => x.type === type), [busy, setBusy] = useState(false)
  return <Empty icon={Table2} title={title} body={body} action={can.structure && !shared && t && <Button data-action="boards.view-bits.add-column" variant="primary" icon={Plus} loading={busy} onClick={async () => { setBusy(true); await addColumn({ name: t.label, type, settings: t.default_settings ?? {} }); setBusy(false) }}>Add {t.label.toLowerCase()} column</Button>} />
}
export const NothingHere = ({ v }: { v: ViewState }) => { const filtered = v.filters > 0 || !!v.q || v.people.length > 0; return <Empty title={filtered ? 'Nothing matches' : 'No items yet'} body={filtered ? 'Change the filter or search to see more.' : 'Items you add to this board show up here.'} action={filtered ? <Button data-action="boards.view-bits.clear-filters" onClick={() => { v.set({ filter: {} }); v.setQ(''); v.setPeople([]) }}>Clear filters</Button> : undefined} /> }
/** Which fields cards show, and which file column supplies the cover. */
export function CardFields({ v, skip }: { v: ViewState; skip?: string }) {
  const { columns } = useBoard(), on = cardColumns(v, columns, skip), files = columns.filter((c) => c.type === 'file')
  return <Popover className="p-3" trigger={<Button data-action="boards.view-bits.card-fields" variant="ghost" icon={SquareCheck}>Card fields</Button>}><div className="grid max-h-80 gap-1.5 overflow-y-auto">{columns.filter((c) => c.key !== skip && c.type !== 'button').map((c) => <Tick key={c.id} label={c.name} on={on.some((x) => x.id === c.id)} set={(x) => v.keep({ card_columns: x ? [...on.map((k) => k.key), c.key] : on.filter((k) => k.id !== c.id).map((k) => k.key) })} />)}</div>{files.length > 0 && <div className="mt-3 border-t border-line pt-3"><ColumnPick label="Cover" none="None" value={v.s.cover_column} columns={files} onChange={(k) => v.keep({ cover_column: k ?? '' })} /></div>}</Popover>
}
const FIRST = new Set<ColumnType>(['status', 'people', 'date', 'timeline', 'tags', 'number'])
export const cardColumns = (v: ViewState, columns: Column[], skip?: string) => (v.s.card_columns ? v.s.card_columns.flatMap((k) => columns.find((c) => c.key === k && k !== skip) ?? []) : columns.filter((c) => c.key !== skip && FIRST.has(c.type)).slice(0, 4))

export const Cover = ({ item, col, className }: { item: Item; col?: Column; className?: string }) => { const { shared } = useBoard(), f = col && (valueOf(item, col) as { id: string; mime: string }[] | null)?.find?.((x) => x.mime?.startsWith('image/')); return f && !shared ? <img src={`/api/v1/files/${f.id}/content`} alt="" loading="lazy" className={cn('w-full object-cover', className)} /> /* eslint-disable-line @next/next/no-img-element */ : null }
export const ItemCard = memo(function ItemCard({ item, fields, cover, color, compact, className }: { item: Item; fields: Column[]; cover?: Column; color?: string; compact?: boolean; className?: string }) {
  const { openItem, columns } = useBoard(), shown = fields.filter((c) => !isEmpty(valueOf(item, c)) || c.type === 'status' || c.type === 'checkbox'), done = isDone(item, columns)
  return <article data-item={item.id} style={color ? { background: `color-mix(in oklab, ${color} 13%, var(--surface))` } : undefined} className={cn('overflow-hidden rounded-lg border border-line bg-surface text-left shadow-1 hover:border-line-strong', className)}><Cover item={item} col={cover} className={compact ? 'h-24' : 'h-32'} />
    <div className="p-2.5"><button data-action="boards.view-bits.open-name" onClick={() => openItem(item.id)} className={cn('block w-full text-left text-sm font-medium hover:underline', done && 'text-ink-2')}><span className="line-clamp-3">{item.name}</span></button>
      {shown.length > 0 && <dl className="mt-1.5 grid gap-0.5">{shown.map((c) => <div key={c.id} className="flex min-h-6 items-center gap-2"><dt className="w-16 shrink-0 truncate text-2xs text-ink-3" title={c.name}>{c.name}</dt><dd className="min-w-0 flex-1 [&>div]:min-h-6 [&>div]:px-1 [&>div]:py-0"><Cell col={c} item={item} done={done} /></dd></div>)}</dl>}
      {(item.update_count > 0 || item.file_count > 0 || item.subitem_count > 0) && <div className="mt-1.5 flex gap-3 text-2xs text-ink-3">{item.update_count > 0 && <span className="flex items-center gap-1" title="Updates"><MessageSquare className="size-3" />{item.update_count}</span>}{item.file_count > 0 && <span className="flex items-center gap-1" title="Files"><Paperclip className="size-3" />{item.file_count}</span>}{item.subitem_count > 0 && <span className="flex items-center gap-1" title="Subitems"><SquareCheck className="size-3" />{item.subitem_count}</span>}</div>}</div></article>
})
/** Inline "add item" for lanes and days. */
export function QuickAdd({ onAdd, label = 'Add item', autoOpen, onClose }: { onAdd: (name: string) => void; label?: string; autoOpen?: boolean; onClose?: () => void }) {
  const [open, setOpen] = useState(!!autoOpen), [t, setT] = useState(''), shut = () => { setOpen(false); setT(''); onClose?.() }
  if (!open) return <Button data-action="boards.view-bits.plus" variant="ghost" size="xs" icon={Plus} className="w-full justify-start" onClick={() => setOpen(true)}>{label}</Button>
  return <Input data-action="boards.view-bits.name-then-enter" autoFocus aria-label={label} placeholder="Name, then Enter" value={t} onChange={(e) => setT(e.target.value)} onBlur={() => { if (t.trim()) onAdd(t.trim()); shut() }} onKeyDown={(e) => { if (e.key === 'Enter' && t.trim()) { onAdd(t.trim()); setT('') } if (e.key === 'Escape') { setT(''); shut() } }} className="h-8 text-sm" />
}
export const ViewBody = ({ children, className }: { children: ReactNode; className?: string }) => <div className={cn('h-full overflow-auto px-4 pb-8 sm:px-6', className)}>{children}</div>
export const PlainCell = ({ col, item }: { col: Column; item: Item }) => { const { columns } = useBoard(); return <CellView col={col} value={valueOf(item, col)} done={isDone(item, columns)} /> }
export type FormRow = { id: string; board_id: string; title: string; description: string | null; token: string; active: boolean; submissions: number; settings: { fields?: { column: string; label?: string; help?: string; required?: boolean }[]; group_id?: string; button?: string; success_message?: string; accent?: string; redirect_url?: string } }
export const useForms = (board: string) => useQuery({ queryKey: ['board', board, 'forms'], queryFn: () => api.get<{ data: FormRow[] } | FormRow[]>(`/boards/${board}/forms`).then((r) => (Array.isArray(r) ? r : r.data)) })
