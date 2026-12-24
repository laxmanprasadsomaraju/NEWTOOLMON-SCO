import type { Filter, Row } from './api'
import type { BoardDef } from './fields'
import { human } from './format'
export type Spec = { type: string; label: string; description?: string; group: string; scope: 'board' | 'global' | 'any'; fields: FieldSpec[] }
export type FieldSpec = { name: string; type: string; label: string; required?: boolean; options?: { value: string; label: string }[]; help?: string; column_types?: string[]; value_of?: string; field_kind?: string }
export type Step = { type: string; [k: string]: unknown }
export type Recipe = { key: string; name: string; description: string; category?: string; trigger: Step; conditions?: Filter; actions: Step[] }
export type Catalog = { triggers: Spec[]; actions: Spec[]; recipes: Recipe[]; tokens?: string[] }
export type Automation = Row & { board_id: string | null; name: string; description?: string | null; enabled: boolean; trigger: Step; conditions: Filter; actions: Step[]; runs?: number; last_run_at?: string | null; last_error?: string | null; next_run_at?: string | null; hook_url?: string; hook_token?: string }
export type Draft = { id?: string; board_id: string | null; name: string; enabled: boolean; trigger: Step | null; conditions: Filter; actions: Step[] }
export type StepResult = { type: string; status?: string; summary?: string; detail?: string; error?: string }
/** People named by their relation to the item instead of by account. */
export const PEOPLE_WORDS = [{ value: 'assignees', label: 'Whoever is assigned' }, { value: 'creator', label: 'Whoever created it' }, { value: 'actor', label: 'Whoever triggered this' }, { value: 'subscribers', label: 'Everyone following it' }]
/** People by their role in the organisation, whoever has it at the time. */
export const ROLE_WORDS = [['owner', 'Every owner'], ['admin', 'Every admin'], ['manager', 'Every manager'], ['member', 'Every member']].map(([v, label]) => ({ value: `role:${v}`, label: label! }))
type Person = string | { kind?: string; id: string }
/** A person, team or role as one string for a picker, and back. */
export const personKey = (p: Person) => (typeof p === 'string' ? p : p.kind && p.kind !== 'user' ? `${p.kind}:${p.id}` : p.id)
export const personOf = (k: string): Person => { const m = /^(role|team):(.+)$/.exec(k); return m ? { kind: m[1]!, id: m[2]! } : k }
/** Calculated columns: automations read these but can't write them. */
export const READONLY_COLUMNS = new Set(['formula', 'mirror', 'rollup', 'auto_number', 'item_id', 'created_log', 'updated_log', 'time_tracking', 'file', 'button'])
const CREATES = new Set(['create_item', 'create_subitem', 'duplicate_item'])
/** The board whose columns and groups a step talks about: its own, the one an earlier step created an item on, or this one. */
export function stepBoard(steps: Step[], at: number, home: string | null): string | null {
  const s = steps[at]; if (!s) return home; if (s.board_id) return s.board_id as string; if (s.target !== 'created') return home
  for (let i = at - 1; i >= 0; i--) if (CREATES.has(steps[i]!.type)) return stepBoard(steps, i, home)
  return home
}
export const createsBefore = (steps: Step[], at: number) => steps.slice(0, at).some((s) => CREATES.has(s.type))
const blank = (v: unknown) => v === undefined || v === null || v === '' || (Array.isArray(v) && !v.length) || (typeof v === 'object' && !Array.isArray(v) && !Object.keys(v as object).length)
/** Drops empty settings, so the engine applies its defaults instead of seeing blanks. */
export const tidy = (s: Step): Step => Object.fromEntries(Object.entries(s).filter(([k, v]) => k === 'type' || !blank(v))) as Step
/** The first thing still to fill in, in words. */
export function missingIn(step: Step, spec?: Spec): string | null { if (!spec) return 'This step is not available any more'; const f = spec.fields.find((x) => x.required && blank(step[x.name])); return f ? `${spec.label}: choose ${f.label.toLowerCase()}` : null }
export function problem(d: Draft, c: Catalog): string | null {
  if (!d.trigger) return 'Choose what starts it'; const t = c.triggers.find((x) => x.type === d.trigger!.type), m = missingIn(d.trigger, t); if (m) return m
  if (t!.scope === 'board' && !d.board_id) return 'This trigger needs a board'; if (!d.actions.length) return 'Add at least one action'
  for (const [i, a] of d.actions.entries()) { const spec = c.actions.find((x) => x.type === a.type), n = missingIn(a, spec); if (n) return n; if (a.target === 'created' && !createsBefore(d.actions, i)) return `${spec!.label}: no earlier step creates an item` }
  return null
}
const value = (v: unknown, options?: { id?: string; value?: string; label: string }[]): string => { const o = options?.find((x) => (x.id ?? x.value) === v); if (o) return o.label; if (Array.isArray(v)) return v.map((x) => value(typeof x === 'object' && x ? (x as { id: string }).id : x, options)).join(', '); return typeof v === 'object' && v ? '' : String(v) }
/** One step as a phrase, using the board's own names where they are known: "Set status: Stage to Done". */
export function phrase(step: Step, spec: Spec | undefined, def?: BoardDef): string {
  if (!spec) return human(step.type); const col = def?.columns.find((c) => c.key === step.column), parts: string[] = []
  const column = step.column ? col?.name ?? human(String(step.column)) : ''; if (column && !spec.label.toLowerCase().split(' ').includes(column.toLowerCase())) parts.push(column); if (step.group_id) parts.push(def?.groups.find((g) => g.id === step.group_id)?.name ?? '')
  const to = step.to ?? step.value; if (!blank(to) && ['set_status', 'set_column', 'status_changed', 'column_changed', 'record_changed'].includes(step.type)) parts.push(`to ${value(to, col?.settings.options)}`)
  if (step.type === 'every') return `Every ${Number(step.interval) > 1 ? `${step.interval} ${step.unit}s` : step.unit ?? ''}${step.at ? ` at ${step.at}` : ''}`
  if (step.type === 'date_arrives') { const n = Number(step.offset_days ?? 0); return `${n ? `${Math.abs(n)} ${Math.abs(n) === 1 ? 'day' : 'days'} ${n < 0 ? 'before' : 'after'}` : 'On'} ${col?.name ?? 'a date'}` }
  if (step.resource) parts.push(human(String(step.resource)).toLowerCase()); if (step.field) parts.push(human(String(step.field)).toLowerCase()); if (step.name) parts.push(`“${step.name}”`)
  if (step.type.startsWith('record_') && step.resource) { const r = human(String(step.resource)), f = step.field && human(String(step.field)).toLowerCase(); return step.type === 'record_created' ? `${r}: a new one` : step.type === 'record_changed' ? `${r}: ${f ? `${f} ${blank(step.to) ? 'changes' : `becomes ${value(step.to).toLowerCase()}`}` : 'anything changes'}` : step.type === 'record_date_arrives' ? (() => { const n = Number(step.offset_days ?? 0); return `${r}: ${n ? `${Math.abs(n)} days ${n < 0 ? 'before' : 'after'} ` : 'on '}${f ?? 'a date'}` })() : `${r}${step.type === 'record_schedule' ? `: every ${step.unit ?? 'day'}${step.at ? ` at ${step.at}` : ''}` : ''}` }
  const rest = parts.filter(Boolean).join(' '); return rest ? `${spec.label}: ${rest}` : spec.label
}
export const suggestName = (d: Draft, c: Catalog, def?: BoardDef) => (d.trigger ? `${phrase(d.trigger, c.triggers.find((t) => t.type === d.trigger!.type), def)}, ${d.actions.map((a) => (c.actions.find((x) => x.type === a.type)?.label ?? human(a.type)).toLowerCase()).join(', ')}`.slice(0, 200) : '')
/** Settings of a recipe step that refer to the board can be guessed when there is only one candidate. */
export function prefill(step: Step, spec: Spec | undefined, def: BoardDef | undefined, writing: boolean): Step {
  if (!spec || !def) return step; const out = { ...step }
  for (const f of spec.fields) if (f.type === 'column' && blank(out[f.name]) && f.column_types?.length) { const c = def.columns.filter((x) => f.column_types!.includes(x.type) && (!writing || !READONLY_COLUMNS.has(x.type)) && x.scope !== 'subitem'); if (c.length === 1 || (c.length && f.required)) out[f.name] = c[0]!.key }
  return out
}
