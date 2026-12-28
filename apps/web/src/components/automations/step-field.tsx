'use client'
import { Braces } from 'lucide-react'
import { useId, useRef } from 'react'
import { PEOPLE_WORDS, personKey, personOf, READONLY_COLUMNS, ROLE_WORDS, type FieldSpec, type Step } from '@/lib/automation'
import { useList, useMembers, useSchema } from '@/lib/data'
import type { BoardDef } from '@/lib/fields'
import { human } from '@/lib/format'
import { MultiSelect } from '@/components/filter-builder'
import { FieldInput } from '@/components/records'
import { BoardPicker } from '@/components/source-picker'
import { Avatar, Button, FormField, Input, Menu, Select, Textarea } from '@/components/ui'
import { PlansInput } from '@/components/onboarding/plans-input'
import { CellInput, CellsInput, RecordInput } from './cell-input'
const WEEK = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']
type P = { spec: FieldSpec; step: Step; set: (v: unknown) => void; def?: BoardDef; writing: boolean; tokens: string[]; error?: string; canCreated: boolean; /** inside a repeat */ canEach?: boolean; /** what triggered it, when that is a record */ record?: string }
/** One setting of a trigger or action. The catalog says what it is; the board and schema say what can go in it. */
export function StepField({ spec: f, step, set, def, writing, tokens, error, canCreated, canEach, record }: P) {
  const members = useMembers().data ?? [], teams = useList('teams', { limit: 200 }, f.type === 'users').data?.data ?? [], schema = useSchema().data?.resources ?? [], v = step[f.name], s = typeof v === 'string' || typeof v === 'number' ? String(v) : '', key = useId()
  const people = members.filter((m) => m.active).map((m) => ({ value: m.user_id, label: m.name, icon: <Avatar name={m.name} src={m.avatar_url} color={m.color} size={20} /> })), columns = (def?.columns ?? []).filter((c) => (!f.column_types || f.column_types.includes(c.type)) && !(writing && READONLY_COLUMNS.has(c.type))), target = def?.columns.find((c) => c.key === step.column)
  if (f.name === 'target') { const words: Record<string, string> = { item: 'This item', created: 'The item an earlier step created', parent: 'Its parent', each: 'What the repeat is at' }, o = (f.options ?? []).filter((x) => x.value === v || (x.value === 'created' ? canCreated : x.value === 'each' ? canEach : true)); return <FormField label={f.label}>{(p) => <Select data-action="automations.step-field.value" {...p} value={s || 'item'} options={o.map((x) => ({ value: x.value, label: words[x.value] ?? x.label }))} onChange={(x) => set(x === 'item' ? undefined : x)} />}</FormField> }
  const wide = ['text', 'long', 'fields', 'url'].includes(f.type)
  return <FormField label={f.label} required={f.required} hint={f.help} error={error} className={wide ? 'sm:col-span-2' : undefined}>{(p) => {
    if (f.type === 'fields') return f.name === 'values' ? <RecordInput resource={step.resource as string} value={(v ?? {}) as Record<string, unknown>} onChange={set} /> : <CellsInput def={def} sub={step.type === 'create_subitem'} value={(v ?? {}) as Record<string, unknown>} onChange={set} />
    if (f.type === 'field') { const dates = f.field_kind === 'date', from = schema.find((r) => r.key === (step.resource ?? record)), o = from ? from.fields.filter((x) => !dates || x.type === 'date' || x.type === 'datetime').map((x) => ({ value: x.name, label: human(x.name) })) : (def?.columns ?? []).filter((c) => !dates || c.type === 'date' || c.type === 'timeline').map((c) => ({ value: c.key, label: c.name })); return <Select data-action="automations.step-field.choose-a-field" {...p} clearable={!f.required} placeholder={!o.length ? 'Nothing to choose from' : f.required ? 'Choose a field' : 'Any field'} value={s || null} options={o} onChange={(x) => set(x ?? undefined)} /> }
    if (f.name === 'field' && step.resource) return <Select data-action="automations.step-field.any-field" {...p} clearable placeholder="Any field" value={s || null} options={(schema.find((r) => r.key === step.resource)?.fields ?? []).map((x) => ({ value: x.name, label: human(x.name) }))} onChange={(x) => set(x ?? undefined)} />
    if ((f.name === 'to' || f.name === 'from') && step.resource) { const rf = schema.find((r) => r.key === step.resource)?.fields.find((x) => x.name === step.field); return rf ? <FieldInput {...p} field={rf} value={v ?? null} onChange={(x) => set(x ?? undefined)} /> : <Input data-action="automations.step-field.choose-a-field-first" {...p} disabled placeholder="Choose a field first" value="" readOnly /> }
    if (f.name === 'weekday') return <Select data-action="automations.step-field.value-2" {...p} clearable value={s || null} options={WEEK.map((l, i) => ({ value: String(i + 1), label: l }))} onChange={(x) => set(x ? Number(x) : undefined)} />
    if (f.value_of === 'column' && target) return <CellInput id={p.id} column={target} value={v} onChange={set} />
    switch (f.type) {
      case 'column': return <Select data-action="automations.step-field.choose-a-column" {...p} clearable={!f.required} value={s || null} placeholder={columns.length ? 'Choose a column' : 'No column of this kind'} options={columns.map((c) => ({ value: c.key, label: c.scope === 'subitem' ? `${c.name} (subitems)` : c.name }))} onChange={(x) => set(x ?? undefined)} />
      case 'status_value': { const c = target ?? def?.columns.find((x) => x.type === 'status'); return <Select data-action="automations.step-field.choose" {...p} clearable value={s || null} placeholder={writing ? 'Choose' : 'Anything'} options={(c?.settings.options ?? []).map((o: { id: string; label: string; color?: string }) => ({ value: o.id, label: o.label, color: o.color }))} onChange={(x) => set(x ?? undefined)} /> }
      case 'group': return <Select data-action="automations.step-field.choose-a-group" {...p} clearable={!f.required} value={s || null} placeholder={f.required ? 'Choose a group' : 'Any group'} options={(def?.groups ?? []).map((g) => ({ value: g.id, label: g.name, color: g.color }))} onChange={(x) => set(x ?? undefined)} />
      case 'board': return <BoardPicker id={p.id} value={s || null} onChange={(x) => set(x ?? undefined)} />
      case 'resource': return <Select data-action="automations.step-field.value-4" {...p} value={s || null} options={schema.filter((r) => !writing || r.can_write).map((r) => ({ value: r.key, label: r.label }))} onChange={(x) => set(x ?? undefined)} />
      case 'user': return <Select data-action="automations.step-field.anyone" {...p} clearable value={s || null} placeholder="Anyone" options={people} onChange={(x) => set(x ?? undefined)} />
      case 'users': return <MultiSelect data-action="automations.step-field.choose-people" id={p.id} label={f.label} placeholder="Choose people" className="h-8.5 w-full" value={(Array.isArray(v) ? v : v ? [v] : []).map(personKey)} options={f.name === 'user_ids' ? people : [...PEOPLE_WORDS, ...people, ...ROLE_WORDS, ...teams.map((t) => ({ value: `team:${t.id}`, label: `Team ${t.name}` }))]} onChange={(x) => set(x.length ? x.map(personOf) : undefined)} />
      case 'enum': return <Select data-action="automations.step-field.value-5" {...p} clearable={!f.required} value={s || null} options={(f.options ?? []).map((o) => ({ ...o, label: o.label === o.label.toUpperCase() ? o.label : human(o.label) }))} onChange={(x) => set(x ?? undefined)} />
      case 'plans': return <PlansInput id={p.id} value={Array.isArray(v) ? v.map(String) : v ? [String(v)] : []} onChange={(x) => set(x.length ? x : undefined)} />
      case 'number': return <Input data-action="automations.step-field.value-6" {...p} type="number" step="any" value={s} onChange={(e) => set(e.target.value === '' ? undefined : Number(e.target.value))} />
      case 'time': return <Input data-action="automations.step-field.value-7" {...p} type="time" value={s} onChange={(e) => set(e.target.value || undefined)} />
      case 'date': return <Input data-action="automations.step-field.value-8" {...p} type="date" value={s} onChange={(e) => set(e.target.value || undefined)} />
      case 'bool': return <Select data-action="automations.step-field.value-9" {...p} clearable value={typeof v === 'boolean' ? String(v) : null} options={[{ value: 'true', label: 'Yes' }, { value: 'false', label: 'No' }]} onChange={(x) => set(x === null ? undefined : x === 'true')} />
      case 'url': return <Input data-action="automations.step-field.https" {...p} type="url" placeholder="https://" value={s} onChange={(e) => set(e.target.value || undefined)} />
      default: return <TokenText key={key} p={p} long={f.type === 'long'} value={typeof v === 'object' && v ? JSON.stringify(v, null, 2) : s} set={(x) => set(x || undefined)} tokens={writing && f.name !== 'item_id' ? tokens : []} />
    }
  }}</FormField>
}
/** Text that can carry details of whatever set the automation off. */
function TokenText({ p, value, set, long, tokens }: { p: object; value: string; set: (v: string) => void; long: boolean; tokens: string[] }) {
  const ref = useRef<HTMLInputElement & HTMLTextAreaElement>(null)
  const put = (t: string) => { const el = ref.current, a = el?.selectionStart ?? value.length, b = el?.selectionEnd ?? a; set(value.slice(0, a) + t + value.slice(b)); setTimeout(() => { el?.focus(); el?.setSelectionRange(a + t.length, a + t.length) }) }
  return <div className="flex items-start gap-1">{long ? <Textarea data-action="automations.step-field.token-text.value" {...p} ref={ref} rows={3} value={value} onChange={(e) => set(e.target.value)} /> : <Input data-action="automations.step-field.token-text.value-2" {...p} ref={ref} value={value} onChange={(e) => set(e.target.value)} />}{tokens.length > 0 && <Menu align="end" trigger={<Button data-action="automations.step-field.insert-a-detail" size="icon" variant="ghost" icon={Braces} aria-label="Insert a detail" />} items={tokens.map((t) => ({ act: 'automations.step-field.option', label: t.replace(/[{}]/g, '').replace(/\./g, ' ').replace(/^./, (c) => c.toUpperCase()), onSelect: () => put(t) }))} />}</div>
}
/** Concrete tokens for this automation: `{column.<key>}` becomes one per column, record fields come from the schema. */
export function tokensFor(all: string[] = [], def: BoardDef | undefined, fields: string[] = []): string[] { return all.flatMap((t) => (t.includes('<key>') ? (def?.columns ?? []).map((c) => t.replace('<key>', c.key)) : t.includes('<field>') ? fields.map((f) => t.replace('<field>', f)) : t.includes('<') ? [] : [t])).filter((t) => (def ? !t.startsWith('{record.') : !/^\{(board|parent|column)\./.test(t))) }
