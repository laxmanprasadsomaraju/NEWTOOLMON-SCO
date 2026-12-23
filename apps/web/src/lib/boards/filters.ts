/** Building, cleaning and evaluating the shared filter language (docs/API.md) for boards. */
import type { Filter, Op } from '@/lib/api'
import { asList, asPeople, cellText, isDateLike, isEmpty, options, spanOf, valueOf } from './cells'
import { addDays, addMonths, startOfMonth, startOfWeek, today } from './dates'
import type { Column, ColumnType, Item, Names, SortRule } from './types'

export type Cond = { field: string; op: Op; value?: unknown }
export type Group = { and: Filter[] } | { or: Filter[] }
export type FieldKind = 'text' | 'number' | 'date' | 'choice' | 'people' | 'bool' | 'presence'
const KIND: Partial<Record<ColumnType, FieldKind>> = {
  number: 'number', rating: 'number', progress: 'number', rollup: 'number', auto_number: 'number', time_tracking: 'number', date: 'date', timeline: 'date', week: 'date', created_log: 'date', updated_log: 'date',
  status: 'choice', dropdown: 'choice', tags: 'choice', country: 'choice', relation: 'choice', record: 'choice', dependency: 'choice', people: 'people', vote: 'people', checkbox: 'bool', file: 'presence', doc: 'presence',
}
export const kindOf = (c: Column): FieldKind => KIND[c.type] ?? 'text'
const pseudo = (key: string, name: string, type: ColumnType): Column => ({ id: key, board_id: '', key, name, type, description: null, settings: {}, width: 150, position: 0, required: false, uniq: false, locked: false, hidden: false, scope: 'item', view_restricted_to: null })
export const NAME_COL = pseudo('name', 'Name', 'text')
/** Built-in fields every board can filter and sort by, shaped like columns so one editor handles both. */
export const BUILTIN: Column[] = [NAME_COL, pseudo('created_at', 'Created', 'date'), pseudo('updated_at', 'Updated', 'date'), pseudo('created_by', 'Created by', 'people')]
export const filterable = (columns: Column[]) => [...BUILTIN, ...columns.filter((c) => c.type !== 'button')]

type OpInfo = { op: Op; label: string; value: 'none' | 'one' | 'many' | 'range' | 'relative' }
const o = (op: Op, label: string, value: OpInfo['value'] = 'none'): OpInfo => ({ op, label, value })
const presence = [o('empty', 'is empty'), o('not_empty', 'is not empty')]
export const OPS: Record<FieldKind, OpInfo[]> = {
  text: [o('contains', 'contains', 'one'), o('not_contains', "doesn't contain", 'one'), o('eq', 'is exactly', 'one'), o('starts_with', 'starts with', 'one'), ...presence],
  number: [o('eq', '=', 'one'), o('ne', '≠', 'one'), o('gt', '>', 'one'), o('gte', '≥', 'one'), o('lt', '<', 'one'), o('lte', '≤', 'one'), o('between', 'is between', 'range'), ...presence],
  date: [o('within', 'is', 'relative'), o('eq', 'is exactly', 'one'), o('lt', 'is before', 'one'), o('gt', 'is after', 'one'), o('between', 'is between', 'range'), ...presence],
  choice: [o('in', 'is any of', 'many'), o('not_in', 'is none of', 'many'), ...presence],
  people: [o('in', 'includes any of', 'many'), o('not_in', 'includes none of', 'many'), ...presence],
  bool: [o('eq', 'is checked'), o('ne', 'is not checked')],
  presence: [...presence].reverse(),
}
export const RELATIVE = ([['today', 'today'], ['tomorrow', 'tomorrow'], ['yesterday', 'yesterday'], ['overdue', 'in the past'], ['this_week', 'this week'], ['next_week', 'next week'], ['last_week', 'last week'], ['this_month', 'this month'], ['next_month', 'next month'], ['last_month', 'last month'], ['next_days', 'in the next … days'], ['last_days', 'in the last … days']] as const).map(([value, label]) => ({ value: value as string, label: label as string }))

export const isGroup = (f: Filter): f is Group => 'and' in f || 'or' in f
export const isCond = (f: Filter): f is Cond => 'field' in f
export const kids = (g: Group): Filter[] => ('and' in g ? g.and : g.or)
export const joiner = (g: Group): 'and' | 'or' => ('and' in g ? 'and' : 'or')
export const mkGroup = (j: 'and' | 'or', list: Filter[]): Group => (j === 'and' ? { and: list } : { or: list })
export const asGroup = (f?: Filter): Group => (!f || !Object.keys(f).length ? { and: [] } : isGroup(f) ? f : { and: [f] })
export const defaultValue = (c: Column, op: OpInfo): unknown => (kindOf(c) === 'bool' ? true : op.value === 'relative' ? 'today' : undefined)
export const newCond = (c: Column): Cond => { const op = OPS[kindOf(c)][0]!; return { field: c.key, op: op.op, value: defaultValue(c, op) } }
const complete = (c: Cond) => (c.op === 'empty' || c.op === 'not_empty' ? true : c.op === 'between' ? Array.isArray(c.value) && c.value.length === 2 && c.value.every((x) => !isEmpty(x)) : !isEmpty(c.value))
/** Drops half-typed conditions, empty groups and columns that no longer exist, so the server never sees them. */
export function clean(f: Filter | undefined, fields?: Set<string>): Filter {
  if (!f || !Object.keys(f).length) return {}
  if (isGroup(f)) { const list = kids(f).map((x) => clean(x, fields)).filter((x) => Object.keys(x).length); return !list.length ? {} : list.length === 1 ? list[0]! : mkGroup(joiner(f), list) }
  if ('not' in f) { const x = clean(f.not, fields); return Object.keys(x).length ? { not: x } : {} }
  return isCond(f) && complete(f) && (!fields || fields.has(f.field)) ? f : {}
}
export const both = (...fs: (Filter | undefined)[]): Filter => { const l = fs.filter((f): f is Filter => !!f && Object.keys(f).length > 0); return !l.length ? {} : l.length === 1 ? l[0]! : { and: l } }
export const countConds = (f?: Filter): number => (!f || !Object.keys(f).length ? 0 : isGroup(f) ? kids(f).reduce((n, x) => n + countConds(x), 0) : 'not' in f ? countConds(f.not) : 1)
/** Saved filters say "me" so a shared view works for whoever opens it. */
export const resolveMe = (f: Filter, me: string): Filter => (isGroup(f) ? mkGroup(joiner(f), kids(f).map((x) => resolveMe(x, me))) : 'not' in f ? { not: resolveMe(f.not, me) } : isCond(f) && Array.isArray(f.value) && f.value.includes('me') ? { ...f, value: f.value.map((v) => (v === 'me' ? me : v)) } : f)
export function personFilter(ids: string[], columns: Column[]): Filter {
  const people = columns.filter((c) => c.type === 'people'); if (!ids.length || !people.length) return {}
  const any = people.map((c) => ({ field: c.key, op: 'in' as const, value: ids })); return any.length === 1 ? any[0]! : { or: any }
}

const BUILTIN_VALUE: Record<string, ((i: Item) => unknown) | undefined> = { name: (i) => i.name, created_at: (i) => i.created_at, updated_at: (i) => i.updated_at, created_by: (i) => (i.created_by ? [i.created_by] : null) }
const textOf = (v: unknown): string => (typeof v === 'object' && v ? Object.values(v).join(' ') : String(v))
/** Client-side evaluation, for colour rules. Mirrors the server: negations match rows with no value. */
export function matches(item: Item, f: Filter | undefined, columns: Map<string, Column>, now = today()): boolean {
  if (!f || !Object.keys(f).length) return true
  if ('and' in f) return f.and.every((x) => matches(item, x, columns, now))
  if ('or' in f) return !f.or.length || f.or.some((x) => matches(item, x, columns, now))
  if ('not' in f) return !matches(item, f.not, columns, now)
  if (!isCond(f)) return true
  const builtin = f.field in BUILTIN_VALUE ? BUILTIN_VALUE[f.field] : undefined, c = builtin ? BUILTIN.find((b) => b.key === f.field) : columns.get(f.field); if (!c) return false
  const raw = builtin ? builtin(item) : valueOf(item, c), k = kindOf(c), v = f.value
  switch (f.op) {
    case 'empty': return isEmpty(raw)
    case 'not_empty': return !isEmpty(raw)
    case 'ne': return !matches(item, { ...f, op: 'eq' }, columns, now)
    case 'not_in': return !matches(item, { ...f, op: 'in' }, columns, now)
    case 'not_contains': return !matches(item, { ...f, op: 'contains' }, columns, now)
    default:
  }
  if (k === 'bool') return !!raw === !!v
  if (isEmpty(raw)) return false
  if (f.op === 'in') { const want = asList(v); return (k === 'people' ? asPeople(raw).map((p) => p.id) : asList(raw)).some((x) => want.includes(x)) }
  if (k === 'date') { const d = builtin ? String(raw).slice(0, 10) : spanOf(item, c)?.start; return !!d && dateMatches(d, f, now) }
  const a = Number(raw), n = Number(v)
  switch (f.op) {
    case 'between': { const [x, y] = v as [unknown, unknown]; return a >= Number(x) && a <= Number(y) }
    case 'gt': return a > n
    case 'gte': return a >= n
    case 'lt': return a < n
    case 'lte': return a <= n
    default:
  }
  if (k === 'number') return a === n
  const s = textOf(raw).toLowerCase(), t = String(v).toLowerCase()
  return f.op === 'contains' ? s.includes(t) : f.op === 'starts_with' ? s.startsWith(t) : s === t
}
function dateMatches(d: string, f: Cond, now: string): boolean {
  const v = f.value as string
  switch (f.op) {
    case 'eq': return d === v
    case 'lt': return d < v
    case 'lte': return d <= v
    case 'gt': return d > v
    case 'gte': return d >= v
    case 'between': { const [a, b] = f.value as [string, string]; return d >= a && d <= b }
    case 'within': { const r = relativeRange(v, now); return !!r && (!r[0] || d >= r[0]) && (!r[1] || d <= r[1]) }
    default: return false
  }
}
/** Inclusive bounds of a relative range. Weeks start on Monday, as in the server's `date_trunc('week')`. */
export function relativeRange(v: unknown, now = today()): [string | null, string | null] | null {
  if (typeof v === 'object' && v) { const r = v as { next_days?: number; last_days?: number }; return r.next_days !== undefined ? [now, addDays(now, r.next_days)] : r.last_days !== undefined ? [addDays(now, -r.last_days), now] : null }
  const w = startOfWeek(now, 1), m = startOfMonth(now), day = (n: number): [string, string] => [addDays(now, n), addDays(now, n)], week = (n: number): [string, string] => [addDays(w, n * 7), addDays(w, n * 7 + 6)], month = (n: number): [string, string] => [addMonths(m, n), addDays(addMonths(m, n + 1), -1)]
  switch (v) {
    case 'today': return day(0)
    case 'tomorrow': return day(1)
    case 'yesterday': return day(-1)
    case 'overdue': return [null, addDays(now, -1)]
    case 'this_week': return week(0)
    case 'next_week': return week(1)
    case 'last_week': return week(-1)
    case 'this_month': return month(0)
    case 'next_month': return month(1)
    case 'last_month': return month(-1)
    case 'this_year': return [`${now.slice(0, 4)}-01-01`, `${now.slice(0, 4)}-12-31`]
    default: return null
  }
}
export const isOverdue = (iso?: string | null) => !!iso && iso < today()
/** The same search, filter and sort the server does, for boards whose items are all here already. */
export function queryLocal(all: Item[], q: { filter?: Filter; sort?: SortRule[]; q?: string; include_subitems?: boolean; parent_id?: string }, columns: Column[], names: Names): Item[] {
  const by = new Map(columns.map((c) => [c.key, c])), text = q.q?.trim().toLowerCase(), list = all.filter((i) => (q.parent_id ? i.parent_id === q.parent_id : q.include_subitems || !i.parent_id) && matches(i, q.filter, by) && (!text || i.name.toLowerCase().includes(text) || columns.some((c) => cellText(c, valueOf(i, c), names).toLowerCase().includes(text))))
  const rank = (i: Item, f: string): number | string | null => { const own = BUILTIN_VALUE[f]; if (own) return String(own(i) ?? '').toLowerCase() || null; const c = by.get(f), v = c && valueOf(i, c); if (!c || isEmpty(v)) return null; if (c.type === 'status' || c.type === 'dropdown') { const n = options(c).findIndex((o) => o.id === asList(v)[0]); return n < 0 ? null : n } if (isDateLike(c)) return spanOf(i, c)?.start ?? null; return typeof v === 'number' ? v : cellText(c, v, names).toLowerCase() }
  return list.sort((a, b) => { for (const s of q.sort ?? []) { const x = rank(a, s.field), y = rank(b, s.field); if (x === y) continue; if (x === null || y === null) return x === null ? 1 : -1; const d = typeof x === 'number' && typeof y === 'number' ? x - y : String(x).localeCompare(String(y), undefined, { numeric: true }); if (d) return s.desc ? -d : d } return a.position - b.position || a.seq - b.seq })
}
