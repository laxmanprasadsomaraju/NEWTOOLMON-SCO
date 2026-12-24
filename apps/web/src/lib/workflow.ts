import type { Filter, Row } from './api'
import { phrase, ROLE_WORDS, stepBoard, type Automation, type Catalog, type Spec, type Step } from './automation'
import { boardFields, resourceFields, type BoardDef, type FieldDef } from './fields'
import type { Resource } from './data'
import { human } from './format'
export type FlowStep = Step & { id: string; branches?: Branch[] }
export type Branch = { name?: string; conditions: Filter; steps: FlowStep[] }
export type Flow = { triggers: Step[]; conditions: Filter; flow: FlowStep[]; settings: { repeat?: 'always' | 'one_at_a_time' | 'once' } }
export type Problem = { step: string | null; field: string; message: string }
export type Template = { key: string; category: string; name: string; description: string; definition: Flow }
export type FlowCatalog = Catalog & { flow: Spec[]; templates: Template[]; figures: { resource: string; key: string; label: string }[] }
export type Workflow = Automation & { kind: 'simple' | 'workflow'; folder: string | null; version: number; published_at: string | null; draft: Flow | null; triggers: Step[]; flow: FlowStep[]; settings: Flow['settings']; open_runs: number }
export type RunStep = { id?: number; path: string; step_id: string; type: string; status: 'ok' | 'failed' | 'waiting' | 'skipped'; summary: string | null; detail: Record<string, any>; started_at?: string; finished_at?: string | null } // eslint-disable-line @typescript-eslint/no-explicit-any
export type Run = Row & { automation_id: string; automation: string; kind: string; board_id: string | null; enabled: boolean; status: string; title: string | null; object_type: string | null; object_id: string | null; object_url?: string; error: string | null; wake_at: string | null; finished_at: string | null; version: number | null; detail: Record<string, any> | null; steps?: RunStep[]; definition?: Flow; started_by?: string | null } // eslint-disable-line @typescript-eslint/no-explicit-any
/** Where a list of steps hangs: the workflow itself, or one way out of a step. */
export type Place = { in: string | null; slot: string }
export const ROOT: Place = { in: null, slot: 'flow' }

/** The ways out of a step: which list, what it means, and whether it leads anywhere else. */
export function waysOf(s: FlowStep): { slot: string; label: string; steps: FlowStep[] }[] {
  const l = (k: string) => (s[k] as FlowStep[] | undefined) ?? []
  switch (s.type) {
    case 'if': return [...(s.branches ?? []).map((b, i) => ({ slot: String(i), label: b.name || (i ? 'Or if' : 'If'), steps: b.steps })), { slot: 'else', label: 'Otherwise', steps: l('else') }]
    case 'for_each': return [{ slot: 'steps', label: 'For each', steps: l('steps') }]
    case 'wait': return s.timeout_amount || l('timeout').length ? [{ slot: 'timeout', label: 'If nothing happens in time', steps: l('timeout') }] : []
    case 'approval': return [{ slot: 'approved', label: 'Approved', steps: l('approved') }, { slot: 'declined', label: 'Declined', steps: l('declined') }]
    default: return []
  }
}
const withWay = (s: FlowStep, slot: string, steps: FlowStep[]): FlowStep => (s.type === 'if' && slot !== 'else' ? { ...s, branches: s.branches!.map((b, i) => (String(i) === slot ? { ...b, steps } : b)) } : { ...s, [slot]: steps })
/** Changes the list at a place, wherever it is nested. */
export function editAt(flow: FlowStep[], at: Place, fn: (l: FlowStep[]) => FlowStep[]): FlowStep[] {
  if (at.in === null) return fn(flow)
  return flow.map((s) => { if (s.id === at.in) { const w = waysOf(s).find((x) => x.slot === at.slot); return withWay(s, at.slot, fn(w?.steps ?? [])) } return waysOf(s).reduce((o, w) => { const n = editAt(w.steps, at, fn); return n.some((x, i) => x !== w.steps[i]) || n.length !== w.steps.length ? withWay(o, w.slot, n) : o }, s) })
}
export function find(flow: FlowStep[], id: string, at: Place = ROOT, before: FlowStep[] = [], each: FlowStep[] = []): { step: FlowStep; at: Place; index: number; /** done for certain by the time this is reached */ before: FlowStep[]; /** repeats around it, outermost first */ each: FlowStep[]; siblings: number } | null {
  for (const [i, s] of flow.entries()) {
    const done = [...before, ...flow.slice(0, i)]; if (s.id === id) return { step: s, at, index: i, before: done, each, siblings: flow.length }
    for (const w of waysOf(s)) { const f = find(w.steps, id, { in: s.id, slot: w.slot }, [...done, s], s.type === 'for_each' ? [...each, s] : each); if (f) return f }
  }
  return null
}
export const all = (flow: FlowStep[]): FlowStep[] => flow.flatMap((s) => [s, ...waysOf(s).flatMap((w) => all(w.steps))])
export const count = (s: FlowStep) => all(waysOf(s).flatMap((w) => w.steps)).length
export function newId(flow: FlowStep[], type: string) { const used = new Set(all(flow).map((s) => s.id)), base = type.slice(0, 30); let n = 1; while (used.has(n === 1 ? base : `${base}_${n}`)) n++; return n === 1 ? base : `${base}_${n}` }
/** A copy with ids of its own, inner steps included. */
export function copyOf(s: FlowStep, flow: FlowStep[]): FlowStep { let known = flow; const go = (x: FlowStep): FlowStep => { const c = { ...x, id: newId(known, x.type) }; known = [...known, { id: c.id, type: x.type }]; return waysOf(x).reduce((o, w) => withWay(o, w.slot, w.steps.map(go)), c) }; return go(s) }
export function blankStep(type: string, flow: FlowStep[]): FlowStep {
  const s: FlowStep = { id: newId(flow, type), type }
  switch (type) {
    case 'if': return { ...s, branches: [{ name: '', conditions: {}, steps: [] }], else: [] }
    case 'wait': return { ...s, mode: 'time', amount: 1, unit: 'days' }
    case 'for_each': return { ...s, over: 'subitems', limit: 50, steps: [] }
    case 'approval': return { ...s, rule: 'any', on_due: 'wait', approved: [], declined: [] }
    default: return s
  }
}
const UNIT: Record<string, string> = { minutes: 'minute', hours: 'hour', days: 'day', working_days: 'working day', weeks: 'week' }
export const span = (n: unknown, unit: unknown) => { const u = UNIT[String(unit ?? 'days')] ?? String(unit); return `${n ?? 1} ${u}${Number(n ?? 1) === 1 ? '' : 's'}` }
/** One step in a few words, for the canvas. */
export function say(s: FlowStep, c: FlowCatalog, def?: BoardDef, people?: (id: string) => string | undefined): string {
  const who = (v: unknown) => (Array.isArray(v) ? v : v ? [v] : []).map((x) => { const id = typeof x === 'object' && x ? (x as { id: string }).id : String(x); return people?.(id) ?? ((x as { kind?: string })?.kind === 'role' ? ROLE_WORDS.find((r) => r.value === `role:${id}`)?.label : (x as { kind?: string })?.kind === 'team' ? 'a team' : undefined) ?? human(id) }).join(', ')
  switch (s.type) {
    case 'wait': return s.mode === 'date' ? `Until ${Number(s.offset_days) ? `${Math.abs(Number(s.offset_days))} days ${Number(s.offset_days) < 0 ? 'before' : 'after'} ` : ''}${def?.columns.find((x) => x.key === s.field)?.name ?? (s.field ? human(String(s.field)).toLowerCase() : 'a date')}` : s.mode === 'condition' ? `Until conditions hold${s.timeout_amount ? `, up to ${span(s.timeout_amount, s.timeout_unit)}` : ''}` : s.mode === 'event' ? `Until: ${phrase((s.on as Step) ?? { type: 'something happens' }, c.triggers.find((t) => t.type === (s.on as Step | undefined)?.type), def)}${s.timeout_amount ? `, up to ${span(s.timeout_amount, s.timeout_unit)}` : ''}` : `${span(s.amount, s.unit)}${s.at ? `, then at ${s.at}` : ''}`
    case 'if': return (s.branches ?? []).map((b, i) => b.name || `Path ${i + 1}`).join(', ') + ', or otherwise'
    case 'update_record': return !s.resource ? '' : `${human(String(s.resource ?? 'record'))}: ${Object.entries((s.values as Record<string, unknown>) ?? {}).map(([k, v]) => `${human(k).toLowerCase()} ${typeof v === 'object' ? '' : human(String(v)).toLowerCase()}`).join(', ')}`
    case 'for_each': return s.over === 'records' ? `Each of the ${human(String(s.resource ?? 'record')).toLowerCase()}` : s.over === 'items' ? 'Each item on a board' : s.over === 'linked' ? 'Each linked item' : 'Each subitem'
    case 'approval': return `${s.title || 'Ask a question'}${s.approvers ? `: ${who(s.approvers)}` : ''}`
    case 'stop': return String(s.reason ?? 'End this run')
    case 'notify': return `${s.to ? `${who(s.to)}: ` : ''}${s.message ?? ''}` || 'Send a notification'
    case 'post_update': return String(s.body ?? '')
    case 'send_email': return `${s.to ?? ''}: ${s.subject ?? ''}`
    default: return phrase(s, c.actions.find((x) => x.type === s.type), def).replace(/^[^:]*: /, '')
  }
}
/** What conditions at a step can look at. */
export function subjectFields(res: Resource | undefined, def: BoardDef | undefined, c: FlowCatalog, sub = false): FieldDef[] {
  if (res) return [...resourceFields(res), ...c.figures.filter((f) => f.resource === res.key).map((f): FieldDef => ({ key: f.key, label: f.label, kind: 'number', format: 'percent' }))]
  return def ? boardFields({ ...def, columns: def.columns.filter((x) => (x.scope === 'subitem') === sub) }) : []
}
export const recordOf = (f: Flow): string | undefined => f.triggers.map((t) => t.resource as string | undefined).find(Boolean)
/** The board whose columns a step talks about. */
export function boardAt(flow: FlowStep[], id: string, home: string | null): string | null {
  const at = find(flow, id); if (!at) return home
  if (at.step.target === 'each') return eachOf(at.each, home).board
  return stepBoard([...at.before, at.step], at.before.length, home)
}
/** What the innermost repeat goes through. */
export function eachOf(each: FlowStep[], home: string | null): { board: string | null; resource?: string; sub: boolean } {
  const e = each.at(-1); if (!e) return { board: null, sub: false }
  return e.over === 'records' ? { board: null, resource: e.resource as string, sub: false } : e.over === 'items' ? { board: (e.board_id as string) ?? home, sub: false } : e.over === 'subitems' ? { board: home, sub: true } : { board: null, sub: false }
}
/** Drops what is empty, so the engine applies its defaults, and what the editor alone needs. */
export function clean(f: Flow): Flow {
  const blank = (v: unknown) => v === undefined || v === null || v === ''
  const one = (s: FlowStep): FlowStep => waysOf(s).reduce((o, w) => withWay(o, w.slot, w.steps.map(one)), Object.fromEntries(Object.entries(s).filter(([, v]) => !blank(v))) as FlowStep)
  return { ...f, triggers: f.triggers.map((t) => Object.fromEntries(Object.entries(t).filter(([, v]) => !blank(v))) as Step), flow: f.flow.map(one) }
}
export const flowOf = (w: Workflow): Flow => w.draft ?? { triggers: w.triggers, conditions: w.conditions ?? {}, flow: w.flow, settings: w.settings ?? {} }
/** `s#2/x` belongs to step `x`, third time round. */
export const round = (path: string) => { const m = [...path.matchAll(/#(\d+)\//g)]; return m.length ? m.map((x) => Number(x[1]) + 1).join('.') : null }
/** A condition that failed, in words. */
export const unmetText = (w: { field: string; op: string; value?: unknown; is?: unknown }) => { const v = (x: unknown): string => (x === null || x === undefined || x === '' ? 'empty' : Array.isArray(x) ? x.map(v).join(' or ') : typeof x === 'object' ? JSON.stringify(x) : human(String(x))); return `${human(w.field)} is ${v(w.is).toLowerCase()}, not ${({ gt: 'more than ', gte: 'at least ', lt: 'less than ', lte: 'at most ' } as Record<string, string>)[w.op] ?? (w.op === 'ne' || w.op === 'not_in' ? 'anything but ' : '')}${w.op === 'empty' ? 'empty' : w.op === 'not_empty' ? 'filled in' : v(w.value).toLowerCase()}` }
