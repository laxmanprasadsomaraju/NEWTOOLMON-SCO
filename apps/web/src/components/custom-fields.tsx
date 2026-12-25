'use client'
import type { Field, Resource } from '@/lib/data'
import { useList } from '@/lib/data'
import { date } from '@/lib/format'
import type { Look } from '@/lib/model'
import { Looked } from '@/components/ontology/lookup-fields'
import { MultiSelect } from '@/components/filter-builder'
import { FieldInput } from '@/components/records'
import { Checkbox, FormField, Input, Pill, Select, UserAvatar } from '@/components/ui'
export const FIELD_TYPES = [{ value: 'text', label: 'Text' }, { value: 'number', label: 'Number' }, { value: 'date', label: 'Date' }, { value: 'checkbox', label: 'Yes or no' }, { value: 'select', label: 'Choice' }, { value: 'multi_select', label: 'Several choices' }, { value: 'url', label: 'Web address' }, { value: 'email', label: 'Email' }, { value: 'user', label: 'Person' }, { value: 'lookup', label: 'Lookup from linked records' }]
export type CustomDef = { id: string; resource: string; key: string; name: string; type: string; settings: { options?: (string | { id: string; label: string; color?: string })[] } & Look; required: boolean; position: number }
export const optionsOf = (d: Pick<CustomDef, 'settings'>) => (d.settings?.options ?? []).map((o) => (typeof o === 'string' ? { value: o, label: o, color: undefined } : { value: o.id, label: o.label, color: o.color }))
/** Record types people can add their own fields to. */
export const takesFields = (r: Resource) => !['ontology', 'admin'].includes(r.module) && !['favorites', 'widgets', 'folders', 'tags', 'templates', 'recurring_rules', 'project_statuses', 'dashboards'].includes(r.key)
/** Fields an organisation added to a record type. Empty while loading, and for people who may not see definitions. */
export function useCustomFields(resource?: Resource['key']) { const q = useList('custom_fields', { filter: { field: 'resource', op: 'eq', value: resource }, sort: 'position', limit: 200 }, !!resource && resource !== 'custom_fields'); return (q.data?.data ?? []) as unknown as CustomDef[] }
const USER: Field = { name: 'user', type: 'ref', of: 'users', required: false, readonly: false }
export function CustomInputs({ resource, value, onChange, error }: { resource: string; value: Record<string, unknown> | undefined; onChange: (v: Record<string, unknown>) => void; error?: { field?: string; message: string } | null }) {
  const defs = useCustomFields(resource).filter((d) => d.type !== 'lookup' || value?.[d.key] !== undefined), v = value ?? {}
  return <>{defs.map((d) => { const x = v[d.key], s = x === null || x === undefined ? '' : String(x), set = (n: unknown) => onChange({ ...v, [d.key]: n === '' || n === undefined ? null : n }); return <FormField key={d.key} data-item={d.key} label={d.name} required={d.required} error={error?.field === `custom.${d.key}` ? error.message : undefined}>{(p) => {
    switch (d.type) {
      case 'lookup': return <output id={p.id} className="flex min-h-8.5 items-center text-sm"><Looked value={x} /></output>
      case 'number': return <Input data-action="custom-fields.value" {...p} type="number" step="any" value={s} onChange={(e) => set(e.target.value === '' ? null : Number(e.target.value))} />
      case 'date': return <Input data-action="custom-fields.inputs.value" {...p} type="date" value={s} onChange={(e) => set(e.target.value)} />
      case 'checkbox': return <span className="flex h-8.5 items-center"><Checkbox data-action="custom-fields.on" label={d.name} checked={x === true} onChange={set} /></span>
      case 'select': return <Select data-action="custom-fields.inputs.value-2" {...p} clearable value={s || null} options={optionsOf(d)} onChange={set} />
      case 'multi_select': return <MultiSelect data-action="custom-fields.inputs.value-3" id={p.id} label={d.name} className="h-8.5" value={Array.isArray(x) ? (x as string[]) : []} options={optionsOf(d)} onChange={(n) => set(n.length ? n : null)} />
      case 'user': return <FieldInput {...p} field={USER} value={x} onChange={set} />
      default: return <Input data-action="custom-fields.inputs.value-4" {...p} type={d.type === 'url' ? 'url' : d.type === 'email' ? 'email' : 'text'} value={s} onChange={(e) => set(e.target.value)} />
    }
  }}</FormField> })}</>
}
export function CustomValue({ def, value }: { def: CustomDef; value: unknown }) {
  if (def.type === 'lookup') return <Looked value={value} />; if (value === null || value === undefined || value === '') return <span className="text-ink-3">Empty</span>; const o = optionsOf(def), name = (v: unknown) => o.find((x) => x.value === v)?.label ?? String(v), hue = (v: unknown) => o.find((x) => x.value === v)?.color
  switch (def.type) {
    case 'date': return <>{date(String(value))}</>; case 'checkbox': return <>{value ? 'Yes' : 'No'}</>; case 'user': return <UserAvatar id={String(value)} size={20} withName />; case 'select': return <Pill color={hue(value)}>{name(value)}</Pill>; case 'multi_select': return <span className="flex flex-wrap gap-1">{(value as unknown[]).map((v) => <Pill key={String(v)} color={hue(v)}>{name(v)}</Pill>)}</span>
    case 'url': return /^https?:\/\//.test(String(value)) ? <a data-action="custom-fields.link" href={String(value)} target="_blank" rel="noreferrer" className="break-all link">{String(value)}</a> : <>{String(value)}</>; case 'email': return <a data-action="custom-fields.value.link" href={`mailto:${value}`} className="link">{String(value)}</a>; default: return <>{String(value)}</>
  }
}
/** What a record looks up from the records linked to it. Nobody types these, so they stand apart from the fields people fill in. */
export function RecordLookups({ resource, row }: { resource: Resource['key']; row: { custom?: unknown } }) {
  const defs = useCustomFields(resource).filter((d) => d.type === 'lookup'), v = (row.custom ?? {}) as Record<string, unknown>; if (!defs.length) return null
  return <dl className="mt-4 grid gap-x-4 gap-y-3 border-t border-line pt-4 text-sm sm:grid-cols-2">{defs.map((d) => <div key={d.key} data-item={d.key}><dt className="text-ink-2">{d.name}</dt><dd className="mt-0.5"><Looked value={v[d.key]} /></dd></div>)}</dl>
}
