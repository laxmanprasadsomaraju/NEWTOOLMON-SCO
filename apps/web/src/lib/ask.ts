/** Building a question by picking fields: where a field goes, which picture suits, and what a picture lacks. */
import { TOGETHER, WIDGETS, type Agg, type GroupBy, type Query, type Settings, type Shown, type WidgetType } from './widgets'
import type { Filter } from './api'
import type { FieldDef, FieldKind } from './fields'

/** A field as the engine offers it. `key` is how a question names it, dots leading through links; `name` is its own short name. */
export type AskField = { key: string; label: string; name: string; kind: 'text' | 'number' | 'date' | 'yes_no' | 'option' | 'person' | 'record' | 'list' | string; format?: string; of?: string; options?: { value: string; label: string; color?: string }[]; group: boolean; sum: boolean; place: 'show' | 'group'; usual: Agg; bucket?: GroupBy['bucket']; title?: boolean; /** A formula: worked out for each record, or on totals. */ level?: 'record' | 'totals'; link?: { to: string; label: string } }
export type Well = 'show' | 'group'
export type Find = (key?: string) => AskField | undefined
export const MOST_GROUPS = 3
const KIND: Record<string, FieldKind> = { person: 'user', record: 'ref', yes_no: 'bool' }
export const toDef = (f: AskField): FieldDef => ({ key: f.key, label: f.label, kind: KIND[f.kind] ?? (f.kind as FieldKind), of: f.of, format: f.format, options: f.options })
/** The links a name leads through: `a.b.c` needs the fields behind `a` and `a.b`. */
export const viasOf = (key: string): string[] => { const p = key.replace(/(^|\.)(custom|formula)\./g, '$1$2~').split('.'); return p.slice(0, -1).map((_, i) => p.slice(0, i + 1).join('.').replace(/~/g, '.')) }
export const isFormula = (key?: string) => !!key?.startsWith('formula.')

/** What was chosen to be shown. Empty when the figure only counts along by itself. */
export const shownOf = (q: Query): Shown[] => q.measures ?? [q.measure]
export const begin = (source: string): Query => ({ source, measure: { agg: 'count' }, measures: [], group_by: [] })
/** Nothing grouped and no figure asked for: the records themselves. */
export const isPlain = (q: Query) => !q.group_by?.length && !!q.measures?.length && q.measures.every((m) => !m.agg)
/** One plain figure is kept the way it always was, so nothing changes for whoever reads it. */
export function withShown(q: Query, l: Shown[]): Query {
  const { measures: _, ...rest } = q, m = l[0]; if (!m) return { ...rest, measure: { agg: 'count' }, measures: [] }
  return l.length === 1 && m.agg && !m.label && !m.format && !m.names ? { ...rest, measure: { agg: m.agg, ...(m.field && { field: m.field }) } } : { ...rest, measure: { ...(m.agg && { agg: m.agg }), ...(m.field && { field: m.field }) }, measures: l }
}
export const withGroups = (q: Query, g: GroupBy[]): Query => ({ ...q, group_by: g })
const groupOf = (f: AskField): GroupBy => ({ field: f.key, ...(f.kind === 'date' && { bucket: f.bucket ?? 'month' }) })
/** Where one click puts a field: figures and names are shown, everything else divides, unless a plain list is being put together. */
export function placeOf(q: Query, f: AskField, find: Find): Well {
  const g = q.group_by ?? [], l = q.measures ?? []; if (f.place === 'show' || !f.group) return 'show'
  return (!g.length && l.some((m) => !m.agg && m.field && find(m.field)?.kind !== 'number')) || g.length >= MOST_GROUPS ? 'show' : 'group'
}
const AGAIN: Agg[] = ['sum', 'avg', 'max', 'min', 'median', 'count_distinct', 'count']
/** Adds a field, at a place in the list when one is given. The same field twice means another way of working it out. */
export function add(q: Query, f: AskField | 'count', well: Well, at?: number): Query {
  if (well === 'group' && f !== 'count') { const g = q.group_by ?? []; if (g.some((x) => x.field === f.key) || g.length >= MOST_GROUPS || !f.group) return q; const n = [...g]; n.splice(at ?? g.length, 0, groupOf(f)); return withGroups(q, n) }
  if (f !== 'count' && f.level === 'totals') { const l = shownOf(q); if (l.some((m) => m.field === f.key)) return q; const n = [...l]; n.splice(at ?? l.length, 0, { agg: 'formula', field: f.key }); return withShown(q, n) }
  const l = shownOf(q), same = f === 'count' ? l.filter((m) => m.agg === 'count' && !m.field) : l.filter((m) => m.field === f.key); if (same.length && (f === 'count' || !q.group_by?.length || !f.sum)) return q
  const m: Shown = f === 'count' ? { agg: 'count' } : { field: f.key, ...(same.length && { agg: AGAIN.find((a) => a !== f.usual && !same.some((s) => s.agg === a)) }) }, n = [...l]; n.splice(at ?? l.length, 0, m); return withShown(q, n)
}
const LIKE = new Set(['bar', 'hbar'])
/** The picture that suits what was asked, without anybody having to choose one. */
export function best(q: Query, find: Find): WidgetType {
  const g = q.group_by ?? [], l = shownOf(q), n = Math.max(1, l.length), first = find(g[0]?.field), adds = l.every((m) => !m.agg || m.agg === 'sum' || m.agg === 'count'); if (!g.length) return n === 1 && !isPlain(q) ? 'number' : 'table'
  if (g.length === 1) return n > 8 ? 'table' : first?.kind === 'date' || g[0]!.bucket ? 'line' : 'bar'
  if (n > 1) return 'table'; if (g.length > 2) return 'pivot'; return adds ? 'stacked_bar' : g[0]!.bucket ? 'line' : 'grouped_bar'
}
/** Most figures a picture can show, as in `most` of `crates/server/src/insight/dashboards.rs`. */
export const most = (t: WidgetType) => (t === 'table' ? 40 : t === 'combo' ? 2 : t === 'scatter' ? 3 : LIKE.has(t) || TOGETHER.includes(t) || ['line', 'area', 'radar'].includes(t) ? 8 : 1)
/** Why a picture can't show this question, in words that say what to do, or null when it can. */
export function unfit(t: WidgetType, q: Query, find: Find, s?: Settings): string | null {
  const g = q.group_by?.length ?? 0, l = shownOf(q), n = Math.max(1, l.length), w = WIDGETS[t], [min, max] = w.groups ?? [0, 0], number = l.some((m) => m.field && find(m.field)?.kind === 'number'); if (w.shape !== 'measure') return null
  if (t === 'table') return n > most(t) ? `Shows ${most(t)} fields at most` : null
  if (t === 'histogram') return number && n === 1 && !g ? null : g ? 'Works without groups' : 'Needs one number in Show'
  if (isPlain(q) && !number) return 'Needs a number, or a field in Group by'
  const need = n > 1 && TOGETHER.includes(t) ? 1 : min
  if (g < need) return need - g > 1 ? 'Needs two fields in Group by' : g ? 'Needs a second field in Group by' : 'Needs a field in Group by'
  const top = n > 1 && t !== 'pivot' ? Math.min(max, 1) : max; if (g > top) return top === 0 ? 'Works without groups' : n > 1 ? 'With several figures it takes one group' : top === 1 ? 'Takes one group only' : `Takes ${top} groups at most`
  if (n > most(t)) return most(t) === 1 ? 'Shows one figure only' : `Shows ${most(t)} figures at most`
  if (w.second && n < 2 && !s?.second?.measure?.agg) return 'Needs a second figure in Show'
  if (t === 'box' && !number) return 'Needs a number in Show'; if (t === 'calendar_heat' && q.group_by?.[0]?.bucket !== 'day') return 'Needs a date by day in Group by'; if (t === 'progress' || t === 'gauge') return null
  return null
}
/** The picture somebody wished for as long as it can show the question, otherwise the best one. Without a wish it is chosen by itself. */
export const settle = (wish: WidgetType | null, q: Query, find: Find, s?: Settings): WidgetType => (wish && !unfit(wish, q, find, s) ? wish : best(q, find))
/** What a figure is called: the way it is worked out and its field. */
export const AGGS: { value: Agg; label: string; short: string }[] = [{ value: 'count', label: 'How many', short: 'How many' }, { value: 'sum', label: 'Total of', short: 'Total' }, { value: 'avg', label: 'Average of', short: 'Average' }, { value: 'min', label: 'Lowest', short: 'Lowest' }, { value: 'max', label: 'Highest', short: 'Highest' }, { value: 'median', label: 'Median of', short: 'Median' }, { value: 'count_distinct', label: 'Different values of', short: 'Different values' }]
export const aggOf = (m: Shown, q: Query, find: Find): Agg | null => m.agg ?? (q.group_by?.length || (q.measures ?? []).some((x) => x.agg) ? find(m.field)?.usual ?? 'count' : null)
/** `sum:minutes`: how a filter after grouping names a figure. */
export const figureKey = (m: Shown, q: Query, find: Find) => (m.agg === 'formula' ? m.field! : m.field ? `${aggOf(m, q, find) ?? 'count'}:${m.field}` : 'count')
/** The question, trimmed to what a kind of picture can show. */
export const fit = (q: Query, type: WidgetType): Query => { const l = q.measures?.slice(0, most(type)), max = WIDGETS[type].groups?.[1] ?? 0; return { ...q, ...(l && { measures: l }), group_by: (q.group_by ?? []).slice(0, (l?.length ?? 1) > 1 && type !== 'table' ? Math.min(1, max) : max) } }

/** A question without a formula, and without anything that asked for it. */
export function withoutFormula(q: Query, key: string): Query {
  const name = `formula.${key}`, is = (f?: string) => !!f && (f === name || f.endsWith(`:${name}`)), cut = (f?: Filter): Filter | undefined => { if (!f || !Object.keys(f).length) return f; const x = f as { and?: Filter[]; or?: Filter[]; not?: Filter; field?: string }, l = x.and ?? x.or; if (l) { const n = l.map(cut).filter((y): y is Filter => !!y); return n.length ? ((x.and ? { and: n } : { or: n }) as Filter) : undefined } if (x.not) { const n = cut(x.not); return n && ({ not: n } as Filter) } return is(x.field) ? undefined : f }
  const formulas = (q.formulas ?? []).filter((f) => f.key !== key), sorts = (q.sort === undefined ? [] : Array.isArray(q.sort) ? q.sort : [q.sort]).filter((s) => !is(typeof s === 'string' ? s.replace(/^-/, '').replace(/:(first|last)$/, '') : s.field)), less = shownOf(q).filter((m) => m.field !== name)
  const { formulas: _f, sort: _s, filter: _i, having: _h, ...rest } = q, filter = cut(q.filter), having = cut(q.having), n: Query = { ...rest, ...(formulas.length && { formulas }), ...(sorts.length && { sort: sorts }), ...(filter && { filter }), ...(having && { having }), group_by: (q.group_by ?? []).filter((g) => g.field !== name) }
  return less.length === shownOf(q).length ? n : withShown(n, less)
}
