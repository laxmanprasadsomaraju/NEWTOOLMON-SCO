import type { Filter, Op } from './api'
import type { FieldKind } from './fields'
export type Cond = { field: string; op: Op; value?: unknown }
export type Flat = { join: 'and' | 'or'; conds: Cond[] }
const isCond = (f: unknown): f is Cond => !!f && typeof f === 'object' && 'field' in f && 'op' in f
/** The builder edits one level of and/or. Deeper filters (from the API) are left alone rather than flattened wrongly. */
export function parseFlat(f: Filter | null | undefined): Flat | null {
  if (!f || !Object.keys(f).length) return { join: 'and', conds: [] }
  if (isCond(f)) return { join: 'and', conds: [f] }
  const join = 'and' in f ? 'and' : 'or' in f ? 'or' : null; if (!join) return null
  const list = (f as Record<string, unknown[]>)[join]!; return list.every(isCond) ? { join, conds: list as Cond[] } : null
}
export const needsValue = (op: Op) => op !== 'empty' && op !== 'not_empty'
const filled = (c: Cond) => !!c.field && (!needsValue(c.op) || (Array.isArray(c.value) ? c.value.length > 0 : c.value !== undefined && c.value !== null && c.value !== ''))
/** Half-typed rows are dropped, so a filter being built never errors or empties the view. */
export function toFilter({ join, conds }: Flat): Filter { const ok = conds.filter(filled); return ok.length ? ({ [join]: ok } as Filter) : {} }
export const both = (...fs: (Filter | null | undefined)[]): Filter => { const ok = fs.filter((f): f is Filter => !!f && Object.keys(f).length > 0); return ok.length > 1 ? { and: ok } : ok[0] ?? {} }
export const OPS: Record<FieldKind, [Op, string][]> = {
  text: [['contains', 'contains'], ['not_contains', "doesn't contain"], ['eq', 'is'], ['ne', 'is not'], ['starts_with', 'starts with'], ['empty', 'is empty'], ['not_empty', 'is not empty']],
  number: [['eq', '='], ['ne', '≠'], ['gt', '>'], ['gte', '≥'], ['lt', '<'], ['lte', '≤'], ['empty', 'is empty'], ['not_empty', 'is not empty']],
  date: [['within', 'is in'], ['eq', 'is'], ['lt', 'is before'], ['gt', 'is after'], ['empty', 'is empty'], ['not_empty', 'is not empty']],
  bool: [['eq', 'is']], option: [['in', 'is any of'], ['not_in', 'is none of'], ['empty', 'is empty'], ['not_empty', 'is not empty']], user: [['in', 'is any of'], ['not_in', 'is none of'], ['empty', 'is empty'], ['not_empty', 'is not empty']],
  ref: [['eq', 'is'], ['ne', 'is not'], ['empty', 'is empty'], ['not_empty', 'is not empty']], list: [['contains', 'includes'], ['not_contains', "doesn't include"], ['empty', 'is empty'], ['not_empty', 'is not empty']],
}
export const WITHIN: [string, unknown, string][] = [['today', 'today', 'today'], ['overdue', 'overdue', 'the past'], ['tomorrow', 'tomorrow', 'tomorrow'], ['yesterday', 'yesterday', 'yesterday'], ['this_week', 'this_week', 'this week'], ['next_week', 'next_week', 'next week'], ['last_week', 'last_week', 'last week'], ['this_month', 'this_month', 'this month'], ['next_month', 'next_month', 'next month'], ['last_month', 'last_month', 'last month'], ['this_year', 'this_year', 'this year'], ['next_7', { next_days: 7 }, 'the next 7 days'], ['next_30', { next_days: 30 }, 'the next 30 days'], ['last_7', { last_days: 7 }, 'the last 7 days'], ['last_30', { last_days: 30 }, 'the last 30 days'], ['last_90', { last_days: 90 }, 'the last 90 days']]
export const withinKey = (v: unknown) => WITHIN.find(([, x]) => JSON.stringify(x) === JSON.stringify(v))?.[0] ?? null
