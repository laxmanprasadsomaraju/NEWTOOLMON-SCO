/** Group footers and chart data, computed from the loaded items so they follow every filter and edit instantly. */
import { asList, asPeople, bucketsFor, groupKeys, isDateLike, isEmpty, isNumeric, NONE, options, spanOf, valueOf } from './cells'
import { bucket, dayNum } from './dates'
import type { ChartSettings, Column, Footer, Item, Names, PersonRef } from './types'

/** A list adds up when something in it is a number; a list of names has no sum. */
const listed = (v: unknown[]) => { const l = v.map((x) => typeof x === 'object' && x && 'value' in x ? x.value : x).filter((x) => x !== null && x !== '').map(Number).filter((n) => !Number.isNaN(n)); return l.length ? l.reduce((a, b) => a + b, 0) : NaN }
export function numberOf(v: unknown): number | null {
  if (isEmpty(v)) return null
  const n = typeof v === 'object' && v && 'minutes' in v ? Number(v.minutes) : Array.isArray(v) ? listed(v) : Number(v); return Number.isNaN(n) ? null : n
}
export function reduce(values: number[], how: Footer): number | null {
  if (how === 'none') return null
  if (how === 'count') return values.length
  if (!values.length) return null
  const sum = values.reduce((a, b) => a + b, 0)
  if (how === 'sum') return sum
  if (how === 'avg') return sum / values.length
  if (how === 'min') return values.reduce((a, b) => Math.min(a, b))
  if (how === 'max') return values.reduce((a, b) => Math.max(a, b))
  const s = [...values].sort((a, b) => a - b), m = s.length >> 1; return s.length % 2 ? s[m]! : (s[m - 1]! + s[m]!) / 2
}
const COUNTS = new Set<Footer>(['filled', 'empty', 'unique', 'percent_filled'])
/** The ways a column can be totalled. What it shows on its own comes first for columns that aren't numbers. */
export function totalsOf(c: Column): [Footer | null, string][] {
  const count: [Footer | null, string][] = [['filled', 'How many are filled in'], ['empty', 'How many are empty'], ['unique', 'How many different values'], ['percent_filled', 'Share filled in']]
  if (c.type === 'button') return []
  if (isNumeric(c) && c.type !== 'auto_number') return [['sum', 'Sum'], ['avg', 'Average'], ['median', 'Median'], ['min', 'Smallest'], ['max', 'Largest'], ...count, ['none', 'Nothing']]
  return [...(['status', 'dropdown', 'people', 'checkbox', 'vote', 'file'].includes(c.type) || isDateLike(c) ? [[null, 'Overview'] as [null, string]] : []), ...count, ['none', 'Nothing']]
}
/** How it is totalled now; null means its own overview. */
export const footerOf = (c: Column): Footer | null => c.settings.footer ?? (isNumeric(c) && c.type !== 'auto_number' ? (c.type === 'rating' || c.type === 'progress' ? 'avg' : 'sum') : null)
export type Summary =
  | { kind: 'battery'; parts: { id: string; label: string; color: string; count: number }[]; total: number }
  | { kind: 'number'; how: Footer; value: number | null }
  | { kind: 'range'; start: string; end: string; days: number }
  | { kind: 'people'; people: PersonRef[] }
  | { kind: 'ratio'; done: number; total: number }
export function summarize(c: Column, items: Item[]): Summary | null {
  if (!items.length) return null
  const total = c.settings.footer; if (total === 'none') return null
  if (total && COUNTS.has(total)) { const full = items.map((i) => valueOf(i, c)).filter((v) => !isEmpty(v)); return { kind: 'number', how: total, value: total === 'filled' ? full.length : total === 'empty' ? items.length - full.length : total === 'unique' ? new Set(full.map((v) => JSON.stringify(v))).size : Math.round((full.length / items.length) * 100) } }
  if (c.type === 'status' || c.type === 'dropdown') {
    const counts = new Map<string, number>(); for (const i of items) for (const k of groupKeys(c, i)) counts.set(k, (counts.get(k) ?? 0) + 1)
    const parts = options(c).filter((o) => counts.has(o.id)).map((o) => ({ id: o.id, label: o.label, color: o.color, count: counts.get(o.id)! })); if (!parts.length) return null
    if (counts.has(NONE)) parts.push({ id: NONE, label: 'Empty', color: '#8b8d98', count: counts.get(NONE)! })
    return { kind: 'battery', parts, total: parts.reduce((n, p) => n + p.count, 0) }
  }
  if (isNumeric(c) && c.type !== 'auto_number') {
    const how = footerOf(c)!
    const values = items.map((i) => numberOf(valueOf(i, c))).filter((n): n is number => n !== null); return values.length ? { kind: 'number', how, value: reduce(values, how) } : null
  }
  if (isDateLike(c)) {
    let start = '', end = ''; for (const i of items) { const s = spanOf(i, c); if (!s) continue; if (!start || s.start < start) start = s.start; if (!end || s.end > end) end = s.end }
    return start ? { kind: 'range', start, end, days: dayNum(end) - dayNum(start) + 1 } : null
  }
  if (c.type === 'people') { const m = new Map<string, PersonRef>(); for (const i of items) for (const p of asPeople(valueOf(i, c))) m.set(p.id, p); return m.size ? { kind: 'people', people: [...m.values()] } : null }
  if (c.type === 'checkbox') return { kind: 'ratio', done: items.filter((i) => valueOf(i, c)).length, total: items.length }
  if (c.type === 'vote' || c.type === 'file') { const n = items.reduce((a, i) => a + asList(valueOf(i, c)).length, 0); return n ? { kind: 'number', how: 'sum', value: n } : null }
  return null
}

export type ChartData = { rows: Record<string, unknown>[]; series: { key: string; label: string; color?: string }[]; colors: Map<string, string> }
type Axis = { keys: (i: Item) => string[]; order: { key: string; label: string; color?: string }[] }
/** X buckets × optional stack buckets. Date columns bucket by period; everything else uses the column's own groups. */
export function chartData(items: Item[], s: ChartSettings, columns: Column[], names: Names, groups: { id: string; name: string; color: string }[]): ChartData {
  const axis = (key: string): Axis | null => {
    if (key === 'group_id') return { keys: (i) => [i.group_id ?? NONE], order: [...groups.map((g) => ({ key: g.id, label: g.name, color: g.color })), { key: NONE, label: 'No group' }] }
    const c = columns.find((x) => x.key === key); if (!c) return null
    if (!isDateLike(c)) return { keys: (i) => groupKeys(c, i), order: bucketsFor(c, items, names) }
    const of = (i: Item) => { const d = spanOf(i, c)?.start; return d ? bucket(d, s.bucket ?? 'month') : null }, m = new Map<string, string>()
    for (const i of items) { const b = of(i); if (b) m.set(b.key, b.label) }
    return { keys: (i) => [of(i)?.key ?? NONE], order: [...[...m].sort((a, b) => a[0].localeCompare(b[0])).map(([k, label]) => ({ key: k, label })), { key: NONE, label: 'No date' }] }
  }
  const x = axis(s.x); if (!x) return { rows: [], series: [], colors: new Map() }
  const y = columns.find((c) => c.key === s.y), stack = s.stack && s.stack !== s.x ? axis(s.stack) : null, how: Footer = y ? s.agg : 'count', cell = new Map<string, number[]>(), seenX = new Set<string>(), seenS = new Set<string>()
  for (const i of items) {
    const v = y ? numberOf(valueOf(i, y)) : 1; if (v === null) continue
    for (const a of x.keys(i)) for (const b of stack ? stack.keys(i) : ['value']) { seenX.add(a); seenS.add(b); const k = `${a}|${b}`, l = cell.get(k); if (l) l.push(v); else cell.set(k, [v]) }
  }
  const series = stack ? stack.order.filter((o) => seenS.has(o.key)).map((o) => ({ key: o.key, label: o.label, color: o.color })) : [{ key: 'value', label: y ? y.name : 'Items' }], xs = x.order.filter((o) => seenX.has(o.key))
  return { series, colors: new Map(xs.filter((o) => o.color).map((o) => [o.key, o.color!])), rows: xs.map((o) => ({ label: o.label, _key: o.key, ...Object.fromEntries(series.map((q) => [q.key, Math.round((reduce(cell.get(`${o.key}|${q.key}`) ?? [], how) ?? 0) * 100) / 100])) })) }
}
