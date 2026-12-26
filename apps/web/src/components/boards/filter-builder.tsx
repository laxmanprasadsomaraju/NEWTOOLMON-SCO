'use client'
import { FolderPlus, Plus, X } from 'lucide-react'
import { forwardRef, type ReactNode } from 'react'
import type { Filter } from '@/lib/api'
import { asList, countries, flag, options } from '@/lib/boards/cells'
import { asGroup, defaultValue, filterable, isCond, isGroup, joiner, kids, kindOf, mkGroup, NAME_COL, newCond, OPS, RELATIVE, type Cond, type Group } from '@/lib/boards/filters'
import type { Column } from '@/lib/boards/types'
import { cn } from '@/lib/format'
import { Avatar, Button, Input, OptionList, Pill, Popover, Select, type Option } from '@/components/ui'
import { useBoard } from './context'
import { DateInput } from './date-picker'
import { RecordPicker, RelationPicker } from './pickers'

/** Nested and/or conditions over every column of the board. */
export function FilterBuilder({ value, onChange, depth = 0 }: { value: Filter | undefined; onChange: (f: Filter) => void; depth?: number }) {
  const g = asGroup(value), list = kids(g), j = joiner(g), { columns } = useBoard(), fields = filterable(columns), put = (l: Filter[], how = j) => onChange(l.length || depth ? mkGroup(how, l) : {})
  return <div className={cn('grid gap-2', depth > 0 && 'rounded-lg border border-line bg-sunken/50 p-2')}>
    {list.map((f, i) => <div key={i} className="flex items-start gap-2"><div className="w-16 shrink-0 pt-1 text-sm text-ink-2">{i === 0 ? 'Where' : i === 1 ? <Select data-action="boards.filter-builder.combine-conditions-with" aria-label="Combine conditions with" className="h-7.5 px-2 text-sm" value={j} options={[{ value: 'and', label: 'And' }, { value: 'or', label: 'Or' }]} onChange={(v) => put(list, v as 'and' | 'or')} /> : <span className="pl-2">{j === 'and' ? 'And' : 'Or'}</span>}</div>
      <div className="min-w-0 flex-1">{isGroup(f) ? <FilterBuilder depth={depth + 1} value={f as Group} onChange={(n) => put(list.map((x, k) => (k === i ? n : x)))} /> : isCond(f) ? <Line c={f} fields={fields} onChange={(n) => put(list.map((x, k) => (k === i ? n : x)))} /> : <span className="text-sm text-ink-3">Custom condition</span>}</div>
      <Button data-action="boards.filter-builder.remove-condition" size="icon" variant="ghost" aria-label="Remove condition" icon={X} onClick={() => put(list.filter((_, k) => k !== i))} /></div>)}
    {!list.length && !depth && <p className="text-sm text-ink-3">No conditions. Every item is shown.</p>}
    <div className="flex gap-1"><Button data-action="boards.filter-builder.add-condition" variant="ghost" icon={Plus} onClick={() => put([...list, newCond(columns.find((c) => c.type === 'status') ?? NAME_COL)])}>Add condition</Button>{depth < 3 && <Button data-action="boards.filter-builder.add-group" variant="ghost" icon={FolderPlus} onClick={() => put([...list, mkGroup(j === 'and' ? 'or' : 'and', [newCond(NAME_COL)])])}>Add group</Button>}</div>
  </div>
}
function Line({ c, fields, onChange }: { c: Cond; fields: Column[]; onChange: (c: Cond) => void }) {
  const col = fields.find((f) => f.key === c.field), ops = col ? OPS[kindOf(col)] : [], op = ops.find((o) => o.op === c.op)
  return <div className="flex flex-wrap items-center gap-1.5"><Select data-action="boards.filter-builder.column" aria-label="Column" className="h-7.5 w-36 text-sm" value={c.field} placeholder="Removed column" options={fields.map((f) => ({ value: f.key, label: f.name }))} onChange={(k) => { const n = fields.find((f) => f.key === k); if (n) onChange(newCond(n)) }} />
    {col && <Select data-action="boards.filter-builder.condition" aria-label="Condition" className="h-7.5 w-36 text-sm" value={c.op} options={ops.map((o) => ({ value: o.op, label: o.label }))} onChange={(v) => { const n = ops.find((o) => o.op === v)!; onChange({ field: c.field, op: n.op, value: n.value === op?.value ? c.value : defaultValue(col, n) }) }} />}
    {col && op && op.value !== 'none' && <ValueInput col={col} kind={op.value} value={c.value} onChange={(value) => onChange({ ...c, value })} />}</div>
}
function ValueInput({ col, kind, value, onChange }: { col: Column; kind: 'one' | 'many' | 'range' | 'relative'; value: unknown; onChange: (v: unknown) => void }): ReactNode {
  const k = kindOf(col), num = (v: string) => (v === '' ? undefined : Number(v)), cls = 'h-7.5 w-32 text-sm'
  if (kind === 'many') return <ChoiceInput col={col} value={asList(value)} onChange={onChange} />
  if (kind === 'relative') { const o = typeof value === 'object' && value ? (value as Record<string, number>) : null, key = o ? Object.keys(o)[0]! : String(value ?? 'today'); return <><Select data-action="boards.filter-builder.period" aria-label="Period" className="h-7.5 w-40 text-sm" value={key} options={RELATIVE} onChange={(v) => onChange(v?.endsWith('_days') ? { [v]: 7 } : v)} />{o && <Input data-action="boards.filter-builder.days" aria-label="Days" type="number" min={0} max={3660} className="h-7.5 w-20 text-sm" value={o[key]} onChange={(e) => onChange({ [key]: Math.max(0, Math.min(3660, Math.round(Number(e.target.value) || 0))) })} />}</> }
  if (kind === 'range') { const [a, b] = Array.isArray(value) ? value : []; const set = (x: unknown, y: unknown) => onChange([x, y]); return <span className="flex items-center gap-1.5 text-sm text-ink-2">{k === 'date' ? <><span className="w-28"><DateInput label="From" value={a} onChange={(v) => set(v, b)} /></span>and<span className="w-28"><DateInput label="To" value={b} onChange={(v) => set(a, v)} /></span></> : <><Input data-action="boards.filter-builder.from" aria-label="From" type="number" step="any" className="h-7.5 w-20 text-sm" value={a ?? ''} onChange={(e) => set(num(e.target.value), b)} />and<Input data-action="boards.filter-builder.to" aria-label="To" type="number" step="any" className="h-7.5 w-20 text-sm" value={b ?? ''} onChange={(e) => set(a, num(e.target.value))} /></>}</span> }
  if (k === 'date') return <span className="w-32"><DateInput label="Date" value={value as string | undefined} onChange={onChange} /></span>
  return <Input data-action="boards.filter-builder.value" aria-label="Value" className={cls} type={k === 'number' ? 'number' : 'text'} step="any" value={value === undefined || value === null ? '' : String(value)} onChange={(e) => onChange(k === 'number' ? num(e.target.value) : e.target.value)} />
}
export function ChoiceInput({ col, value, onChange }: { col: Column; value: string[]; onChange: (v: string[]) => void }) {
  const { people, names } = useBoard()
  const opts: Option[] = kindOf(col) === 'people' ? [{ value: 'me', label: 'Me, whoever is looking' }, ...[...people.values()].filter((p) => col.type === 'people' || p.kind === 'user').map((p) => ({ value: p.id, label: p.name, icon: <Avatar name={p.name} src={p.avatar} color={p.color} size={18} /> }))] : col.type === 'tags' ? [...names.tags].map(([id, t]) => ({ value: id, label: t.name, color: t.color })) : col.type === 'country' ? countries().map((c) => ({ value: c.code, label: `${flag(c.code)} ${c.name}` })) : options(col).map((o) => ({ value: o.id, label: o.label, color: o.color }))
  if (col.type === 'relation' || col.type === 'record' || col.type === 'dependency') return <LinkedChoice col={col} value={value} onChange={onChange} />
  const chosen = opts.filter((o) => value.includes(o.value))
  return <Popover trigger={<Chosen list={chosen} />}><OptionList data-action="boards.filter-builder.option-list" search multiple options={opts} value={value} onPick={(v) => onChange(value.includes(v) ? value.filter((x) => x !== v) : [...value, v])} /></Popover>
}
/** Linked items and records are searched, not listed: there may be thousands. */
function LinkedChoice({ col, value, onChange }: { col: Column; value: string[]; onChange: (v: string[]) => void }) {
  const { names } = useBoard(), own = value.map((id) => ({ value: id, label: names.labels.get(id) ?? 'Linked item' }))
  return <Popover trigger={<Chosen list={own} />}>{col.type === 'record' ? <RecordPicker col={col} value={value} onPick={(v) => onChange(v ?? [])} /> : <RelationPicker col={col.type === 'dependency' ? { ...col, settings: { board_ids: [col.board_id] } } : { ...col, settings: { ...col.settings, multiple: true } }} value={value} onPick={(v) => onChange(v ?? [])} />}</Popover>
}
const Chosen = forwardRef<HTMLButtonElement, { list: Option[] }>(function Chosen({ list, ...p }, ref) { return <button data-action="boards.filter-builder.values" ref={ref} type="button" aria-label="Values" {...p} className="field flex h-7.5 w-44 items-center gap-1 overflow-hidden px-2 text-left text-sm">{list.length ? list.slice(0, 2).map((o) => <Pill key={o.value} color={o.color}>{o.label}</Pill>) : <span className="text-ink-3">Choose</span>}{list.length > 2 && <span className="text-xs text-ink-3">+{list.length - 2}</span>}</button> })
