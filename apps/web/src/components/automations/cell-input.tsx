'use client'
import { useMembers, useResource } from '@/lib/data'
import type { BoardDef } from '@/lib/fields'
import { human } from '@/lib/format'
import { READONLY_COLUMNS } from '@/lib/automation'
import { MultiSelect } from '@/components/filter-builder'
import { FieldInput } from '@/components/records'
import { Avatar, Button, IconButton, Input, Menu, Select } from '@/components/ui'
import { Plus, X } from 'lucide-react'
type Column = BoardDef['columns'][number]
const arr = (v: unknown) => (Array.isArray(v) ? v : v ? [v] : [])
/** A fixed value for a column, in the shape the engine stores for that type. Anything unusual is typed as text, where tokens work too. */
export function CellInput({ column, value, onChange, id }: { column: Column; value: unknown; onChange: (v: unknown) => void; id?: string }) {
  const members = useMembers().data ?? [], label = column.name, options = (column.settings?.options ?? []).map((o: { id: string; label: string; color?: string }) => ({ value: o.id, label: o.label, color: o.color })), s = typeof value === 'string' || typeof value === 'number' ? String(value) : ''
  switch (column.type) {
    case 'status': return <Select data-action="automations.cell-input.value" id={id} aria-label={label} clearable value={s || null} options={options} onChange={(v) => onChange(v ?? undefined)} />
    case 'dropdown': case 'tags': return column.type === 'tags' || column.settings?.multiple ? <MultiSelect data-action="automations.cell-input.value-2" id={id} label={label} value={arr(value) as string[]} options={options} onChange={(v) => onChange(v.length ? v : undefined)} /> : <Select data-action="automations.cell-input.value-3" id={id} aria-label={label} clearable value={s || null} options={options} onChange={(v) => onChange(v ?? undefined)} />
    case 'people': return <MultiSelect data-action="automations.cell-input.value-4" id={id} label={label} value={arr(value).map((p) => (typeof p === 'object' && p ? (p as { id: string }).id : String(p)))} options={members.map((m) => ({ value: m.user_id, label: m.name, icon: <Avatar name={m.name} src={m.avatar_url} color={m.color} size={20} /> }))} onChange={(v) => onChange(v.length ? v.map((x) => ({ id: x, kind: 'user' })) : undefined)} />
    case 'checkbox': return <Select data-action="automations.cell-input.value-5" id={id} aria-label={label} clearable value={typeof value === 'boolean' ? String(value) : null} options={[{ value: 'true', label: 'Ticked' }, { value: 'false', label: 'Not ticked' }]} onChange={(v) => onChange(v === null ? undefined : v === 'true')} />
    case 'number': case 'rating': case 'progress': return <Input data-action="automations.cell-input.value-6" id={id} aria-label={label} type="number" step="any" value={s} onChange={(e) => onChange(e.target.value === '' ? undefined : Number(e.target.value))} />
    case 'date': return <Input data-action="automations.cell-input.date" id={id} aria-label={label} type="date" value={(value as { date?: string } | undefined)?.date ?? ''} onChange={(e) => onChange(e.target.value ? { date: e.target.value } : undefined)} />
    case 'timeline': case 'week': { const t = (value ?? {}) as { start?: string; end?: string }, put = (p: object) => { const n = { ...t, ...p } as typeof t; onChange(n.start || n.end ? n : undefined) }; return <span className="flex gap-1.5"><Input data-action="automations.cell-input.start" id={id} aria-label={`${label} start`} type="date" value={t.start ?? ''} onChange={(e) => put({ start: e.target.value })} /><Input data-action="automations.cell-input.end" aria-label={`${label} end`} type="date" value={t.end ?? ''} onChange={(e) => put({ end: e.target.value })} /></span> }
    default: return <Input data-action="automations.cell-input.value-7" id={id} aria-label={label} value={s} onChange={(e) => onChange(e.target.value || undefined)} />
  }
}
type Entry = { key: string; label: string; input: (v: unknown, set: (v: unknown) => void) => React.ReactNode }
/** Values for several fields; only the ones added are sent. */
function Entries({ entries, value, onChange, empty }: { entries: Entry[]; value: Record<string, unknown>; onChange: (v: Record<string, unknown>) => void; empty: string }) {
  const keys = Object.keys(value), left = entries.filter((e) => !(e.key in value))
  return <div className="grid gap-2">{keys.map((k) => { const e = entries.find((x) => x.key === k); return <div key={k} data-item={k} className="grid grid-cols-[8rem_minmax(0,1fr)_auto] items-center gap-2 max-sm:grid-cols-[minmax(0,1fr)_auto]"><span className="truncate text-sm text-ink-2 max-sm:col-span-2">{e?.label ?? human(k)}</span>{e ? e.input(value[k], (v) => onChange({ ...value, [k]: v ?? null })) : <span className="text-sm text-ink-3">No longer exists</span>}<IconButton data-action="automations.cell-input.remove" label={`Remove ${e?.label ?? k}`} icon={X} onClick={() => { const n = { ...value }; delete n[k]; onChange(n) }} /></div> })}
    {left.length ? <Menu trigger={<Button data-action="automations.cell-input.add-a-value" size="xs" icon={Plus} className="justify-self-start">Add a value</Button>} items={left.map((e) => ({ act: 'automations.cell-input.option', label: e.label, onSelect: () => onChange({ ...value, [e.key]: null }) }))} /> : !entries.length && <p className="text-sm text-ink-3">{empty}</p>}</div>
}
export function CellsInput({ def, sub, value, onChange }: { def?: BoardDef; sub: boolean; value: Record<string, unknown>; onChange: (v: Record<string, unknown>) => void }) { return <Entries value={value} onChange={onChange} empty="Choose a board with columns first." entries={(def?.columns ?? []).filter((c) => (c.scope === 'subitem') === sub && !READONLY_COLUMNS.has(c.type)).map((c) => ({ key: c.key, label: c.name, input: (v, set) => <CellInput column={c} value={v ?? undefined} onChange={set} /> }))} /> }
export function RecordInput({ resource, value, onChange }: { resource?: string; value: Record<string, unknown>; onChange: (v: Record<string, unknown>) => void }) {
  const r = useResource(resource ?? '')
  return <Entries value={value} onChange={onChange} empty="Choose a record type first." entries={(r?.fields ?? []).filter((f) => !f.readonly && f.type !== 'json').map((f) => ({ key: f.name, label: human(f.name), input: (v, set) => (typeof v === 'string' && v.includes('{')) || ['text', 'long'].includes(f.type) ? <Input data-action="automations.cell-input.record.value" aria-label={human(f.name)} value={v === null || v === undefined ? '' : String(v)} onChange={(e) => set(e.target.value)} /> : <FieldInput field={f} value={v} onChange={set} /> }))} />
}
