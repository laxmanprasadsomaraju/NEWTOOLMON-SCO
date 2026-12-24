'use client'
/** Where a looked-up value comes from: across which link, which field, combined how, and only from which records. */
import type { Filter, Op } from '@/lib/api'
import type { FieldOf, Look, Way } from '@/lib/model'
import { Button, FormField, Input, Select } from '@/components/ui'
export const AGGS = [['list', 'Show the values'], ['sum', 'Sum'], ['avg', 'Average'], ['min', 'Smallest'], ['max', 'Largest'], ['median', 'Median'], ['count', 'Count'], ['count_unique', 'Count of different values'], ['percent_done', 'Percent done']].map(([value, label]) => ({ value: value!, label: label! }))
const OPS = [['eq', 'is'], ['ne', 'is not'], ['gt', 'is more than'], ['lt', 'is less than'], ['contains', 'contains'], ['empty', 'is empty'], ['not_empty', 'is filled in']].map(([value, label]) => ({ value: value!, label: label! }))
const NUMERIC = new Set(['num', 'money', 'pct', 'int', 'number', 'rating', 'progress'])
export function LookupFields({ value: v, onChange, ways, fields }: { value: Look; onChange: (v: Look) => void; ways: Way[]; fields: FieldOf[] }) {
  if (!ways.length) return <p className="rounded-md bg-sunken p-3 text-sm text-ink-2">A lookup shows a value from linked records. Add a link to another table first.</p>
  const here = ways.filter((w) => !w.back), back = ways.filter((w) => w.back), way = ways.find((w) => w.value === v.through)
  return <div className="grid gap-3"><div className="grid gap-3 sm:grid-cols-3"><FormField label="Through">{(p) => <Select data-action="ontology.lookup.through" {...p} value={v.through} options={[...here.map((w) => ({ value: w.value, label: w.label })), ...back.map((w) => ({ value: w.value, label: w.label, hint: 'links here' }))]} onChange={(through) => onChange({ through, field: null, filter: null, agg: ways.find((w) => w.value === through)?.back ? 'count' : 'list' })} />}</FormField>
    <FormField label="Show">{(p) => <Select data-action="ontology.lookup.show" {...p} disabled={!way} value={v.field} options={fields} onChange={(field) => onChange({ ...v, field })} />}</FormField><FormField label="Combine as">{(p) => <Select data-action="ontology.lookup.combine-as" {...p} value={v.agg ?? 'list'} options={AGGS} onChange={(agg) => onChange({ ...v, agg })} />}</FormField></div>{way && <Only fields={fields} value={v.filter} onChange={(filter) => onChange({ ...v, filter })} />}</div>
}
/** One condition on the linked records. */
export function Only({ fields, value, onChange }: { fields: FieldOf[]; value?: Filter | null; onChange: (f: Filter | null) => void }) {
  if (!value || !Object.keys(value).length) return <div><Button data-action="ontology.lookup.add-condition" size="xs" onClick={() => onChange({ field: fields[0]?.value ?? 'name', op: 'eq', value: '' })}>Only some of them</Button></div>
  if (!('field' in value)) return <p className="flex items-center gap-2 text-sm text-ink-2">Only records that meet several conditions, set outside this screen.<Button data-action="ontology.lookup.clear-conditions" size="xs" onClick={() => onChange(null)}>Use all</Button></p>
  const c = value as { field: string; op: Op; value?: unknown }, f = fields.find((x) => x.value === c.field), text = c.value === undefined || c.value === null ? '' : String(c.value), bare = c.op === 'empty' || c.op === 'not_empty', bool = f?.type === 'bool' || f?.type === 'checkbox'
  return <fieldset className="flex flex-wrap items-center gap-2"><legend className="mb-1 text-sm font-medium text-ink-2">Only where</legend><Select data-action="ontology.lookup.condition-field" aria-label="Field" className="w-40" value={c.field} options={fields} onChange={(x) => x && onChange({ field: x, op: 'eq', value: '' })} /><Select data-action="ontology.lookup.condition" aria-label="Condition" className="w-32" value={c.op} options={OPS} onChange={(op) => op && onChange({ ...c, op: op as Op })} />
    {!bare && (f?.choices || bool ? <Select data-action="ontology.lookup.condition-choice" aria-label="Choice" className="w-40" value={text || null} options={bool ? [{ value: 'true', label: 'Yes' }, { value: 'false', label: 'No' }] : f!.choices!} onChange={(x) => onChange({ ...c, value: bool ? x === 'true' : x })} /> : <Input data-action="ontology.lookup.condition-value" aria-label="Value" className="w-40" type={NUMERIC.has(f?.type ?? '') ? 'number' : f?.type === 'date' ? 'date' : 'text'} value={text} onChange={(e) => onChange({ ...c, value: NUMERIC.has(f?.type ?? '') && e.target.value !== '' ? Number(e.target.value) : e.target.value })} />)}<Button data-action="ontology.lookup.remove-condition" size="xs" variant="ghost" onClick={() => onChange(null)}>Use all</Button></fieldset>
}
/** A looked-up value as it comes from the engine: a list of what was found, or one figure. */
export function Looked({ value }: { value: unknown }) {
  if (value === null || value === undefined || (Array.isArray(value) && !value.length)) return <span className="text-ink-3">Empty</span>
  if (Array.isArray(value)) return <>{value.map((x) => (x as { text?: string }).text ?? '').filter(Boolean).join(', ')}</>
  if (typeof value === 'object') return <span className="text-ink-3">{(value as { error?: string }).error ?? 'Not available'}</span>
  return <>{typeof value === 'number' || /^-?\d+(\.\d+)?$/.test(String(value)) ? new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 }).format(Number(value)) : String(value)}</>
}
