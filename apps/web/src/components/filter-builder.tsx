'use client'
import { Plus, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import type { Filter, Op } from '@/lib/api'
import type { FieldDef } from '@/lib/fields'
import { needsValue, OPS, parseFlat, toFilter, WITHIN, withinKey, type Cond, type Flat } from '@/lib/filters'
import { useMembers } from '@/lib/data'
import { RefPicker, TagInput } from '@/components/records'
import { Avatar, Button, IconButton, Input, OptionList, Popover, Select, type Option } from '@/components/ui'

/** Builds an and/or filter over a source's fields. Emits only complete conditions. */
export function FilterBuilder({ fields, value, onChange, empty = 'Everything is included.' }: { fields: FieldDef[]; value: Filter | null | undefined; onChange: (f: Filter) => void; empty?: string }) {
  const [draft, setDraft] = useState<Flat | null>(() => parseFlat(value)), sent = JSON.stringify(value ?? {})
  useEffect(() => { if (!draft || JSON.stringify(toFilter(draft)) !== sent) setDraft(parseFlat(value)) }, [sent]) // eslint-disable-line react-hooks/exhaustive-deps -- follow outside changes, keep half-typed rows
  if (!draft) return <p className="text-sm text-ink-2">This filter was written through the API and is too detailed to edit here. <Button data-action="filter-builder.start-over" variant="link" onClick={() => { setDraft({ join: 'and', conds: [] }); onChange({}) }}>Start over</Button></p>
  const put = (f: Flat) => { setDraft(f); onChange(toFilter(f)) }, edit = (i: number, c: Partial<Cond>) => put({ ...draft, conds: draft.conds.map((x, k) => (k === i ? { ...x, ...c } : x)) })
  return <div className="grid gap-2">{!draft.conds.length && <p className="text-sm text-ink-3">{empty}</p>}
    {draft.conds.map((c, i) => { const f = fields.find((x) => x.key === c.field), ops = OPS[f?.kind ?? 'text']; return <div key={i} className="flex flex-wrap items-center gap-1.5"><span className="w-10 text-sm text-ink-3">{i === 0 ? 'Where' : i === 1 ? <button data-action="filter-builder.switch-between-and-or" type="button" title="Switch between and / or" onClick={() => put({ ...draft, join: draft.join === 'and' ? 'or' : 'and' })} className="rounded px-1 underline decoration-dotted hover:bg-hover hover:text-ink">{draft.join}</button> : draft.join}</span>
      <Select data-action="filter-builder.field" aria-label="Field" className="h-8 w-36" value={c.field} options={fields.map((x) => ({ value: x.key, label: x.label }))} onChange={(k) => { const nf = fields.find((x) => x.key === k); if (nf) edit(i, { field: nf.key, op: OPS[nf.kind][0]![0], value: undefined }) }} />
      <Select data-action="filter-builder.comparison" aria-label="Comparison" className="h-8 w-32" value={c.op} options={ops.map(([value, label]) => ({ value, label }))} onChange={(o) => o && edit(i, { op: o as Op, ...(o === 'within' || c.op === 'within' ? { value: undefined } : {}) })} />
      {f && needsValue(c.op) && <div className="min-w-36 flex-1"><ValueInput field={f} op={c.op} value={c.value} onChange={(value) => edit(i, { value })} /></div>}<IconButton data-action="filter-builder.remove-condition" label="Remove condition" icon={X} onClick={() => put({ ...draft, conds: draft.conds.filter((_, k) => k !== i) })} /></div> })}
    <div><Button data-action="filter-builder.add-condition" variant="ghost" icon={Plus} disabled={!fields.length} onClick={() => { const f = fields[0]!; setDraft({ ...draft, conds: [...draft.conds, { field: f.key, op: OPS[f.kind][0]![0] }] }) }}>Add condition</Button></div></div>
}
function ValueInput({ field, op, value, onChange }: { field: FieldDef; op: Op; value: unknown; onChange: (v: unknown) => void }) {
  const members = useMembers().data ?? [], s = value === undefined || value === null ? '' : String(value), label = `${field.label} value`
  if (field.kind === 'option' || field.kind === 'user') return <MultiSelect data-action="filter-builder.value" label={label} value={Array.isArray(value) ? (value as string[]) : s ? [s] : []} onChange={onChange} options={field.kind === 'user' ? members.map((m) => ({ value: m.user_id, label: m.name, icon: <Avatar name={m.name} src={m.avatar_url} color={m.color} size={20} /> })) : field.options ?? []} />
  if (field.kind === 'bool') return <Select data-action="filter-builder.value-input.value" aria-label={label} className="h-8" value={value === undefined ? null : s} options={[{ value: 'true', label: 'Yes' }, { value: 'false', label: 'No' }]} onChange={(v) => onChange(v === 'true')} />
  if (field.kind === 'date' && op === 'within') return <Select data-action="filter-builder.value-input.value-2" aria-label={label} className="h-8" value={withinKey(value)} options={WITHIN.map(([v, , l]) => ({ value: v, label: l }))} onChange={(k) => onChange(WITHIN.find(([x]) => x === k)?.[1])} />
  if (field.kind === 'date') return <Input data-action="filter-builder.value-input.value-3" aria-label={label} type="date" className="h-8" value={s} onChange={(e) => onChange(e.target.value)} />
  if (field.kind === 'number') return <Input data-action="filter-builder.value-input.value-4" aria-label={label} type="number" step="any" className="h-8" value={s} onChange={(e) => onChange(e.target.value === '' ? undefined : Number(e.target.value))} />
  if (field.kind === 'ref') return <RefPicker data-action="filter-builder.value-input.value-5" aria-label={label} className="h-8" resource={field.of!} value={s || null} onChange={onChange} />
  if (field.kind === 'list') return <TagInput value={Array.isArray(value) ? (value as string[]) : s ? [s] : []} onChange={onChange} />
  return <Input data-action="filter-builder.value-input.value-6" aria-label={label} className="h-8" value={s} onChange={(e) => onChange(e.target.value)} />
}
export function MultiSelect({ value, onChange, options, label, placeholder = 'Choose', id, className, 'data-action': act }: { 'data-action'?: string; value: string[]; onChange: (v: string[]) => void; options: Option[]; label: string; placeholder?: string; id?: string; className?: string }) {
  const names = value.map((v) => options.find((o) => o.value === v)?.label).filter(Boolean)
  return <Popover trigger={<button type="button" data-action={act} id={id} aria-label={id ? undefined : label} className={`field flex h-8 items-center text-left ${className ?? ''}`}><span className={names.length ? 'truncate' : 'truncate text-ink-3'}>{names.length ? names.join(', ') : placeholder}</span></button>}><OptionList multiple data-action={act} options={options} value={value} onPick={(v) => onChange(value.includes(v) ? value.filter((x) => x !== v) : [...value, v])} /></Popover>
}
