import type { Filter, Op } from './api'
import type { FieldKind } from './fields'
export type Cond = { field: string; op: Op; value?: unknown }
/** How conditions stand together: by their number, in brackets. */
export type Tree = number | Bracket | { not: Tree }
export type Bracket = { op: 'and' | 'or'; of: Tree[] }
export type Built = { conds: Cond[]; tree: Bracket }
const isCond = (f: unknown): f is Cond => !!f && typeof f === 'object' && 'field' in f && 'op' in f
export const NONE: Built = { conds: [], tree: { op: 'and', of: [] } }
/** Takes a kept filter apart into conditions and their order. Null when it holds something that is no condition. */
export function parse(f: Filter | null | undefined): Built | null {
  if (!f || !Object.keys(f).length) return NONE
  const conds: Cond[] = [], walk = (x: unknown): Tree | null => {
    if (isCond(x)) return conds.push(x) - 1
    if (!x || typeof x !== 'object') return null
    if ('not' in x) { const t = walk((x as { not: unknown }).not); return t === null ? null : { not: t } }
    const op = 'and' in x ? 'and' : 'or' in x ? 'or' : null; if (!op) return null
    const of = (x as Record<string, unknown[]>)[op]!.map(walk); return of.some((t) => t === null) ? null : { op, of: of as Tree[] }
  }, t = walk(f); return t === null ? null : { conds, tree: typeof t === 'object' && 'op' in t ? t : { op: 'and', of: [t] } }
}
export const needsValue = (op: Op) => op !== 'empty' && op !== 'not_empty'
/** Another field on the right side. */
export const other = (v: unknown): string | null => (v && typeof v === 'object' && 'field' in v ? String((v as { field: unknown }).field) : null)
const filled = (c: Cond) => !!c.field && (c.op === 'between' ? Array.isArray(c.value) && c.value.length === 2 && c.value.every((x) => x !== undefined && x !== null && x !== '') : !needsValue(c.op) || (Array.isArray(c.value) ? c.value.length > 0 : c.value !== undefined && c.value !== null && c.value !== '' && other(c.value) !== ''))
/** Half-typed rows are dropped, so a filter being built never errors or empties the view. */
export function toFilter({ conds, tree }: Built): Filter {
  const put = (t: Tree): Filter | null => {
    if (typeof t === 'number') return conds[t] && filled(conds[t]!) ? (conds[t] as Filter) : null
    if ('not' in t) { const x = put(t.not); return x && ({ not: x } as Filter) }
    const of = t.of.map(put).filter((x): x is Filter => !!x); return !of.length ? null : of.length === 1 && t !== tree ? of[0]! : ({ [t.op]: of } as Filter)
  }; return put(tree) ?? {}
}
/** A, B … Z, AA. */
export const letter = (i: number): string => (i < 26 ? '' : letter(Math.floor(i / 26) - 1)) + String.fromCharCode(65 + (i % 26))
/** `(A and B) or C`. */
export const spell = (t: Tree, inside = false): string => (typeof t === 'number' ? letter(t) : 'not' in t ? `not ${typeof t.not === 'number' ? letter(t.not) : `(${spell(t.not)})`}` : ((s) => (inside && t.of.length > 1 ? `(${s})` : s))(t.of.map((x) => spell(x, true)).join(` ${t.op} `)))
/** Reads what somebody wrote with letters. A text is what is wrong with it, in the words the engine uses (`crates/core/src/filter.rs`). */
export function read(logic: string, count: number): Bracket | string {
  const bad = /[^A-Za-z()\s]/.exec(logic); if (bad) return `\`${bad[0]}\` can't be read here. Write letters, and, or, not and brackets, such as (A and B) or C`
  const w = logic.toUpperCase().match(/[A-Z]+|[()]/g) ?? [], used = new Set<number>(); let at = 0
  const wrong = (m: string): never => { throw new Error(m) }, joined = (op: 'and' | 'or', l: Tree[]): Tree => (l.length === 1 ? l[0]! : { op, of: l })
  const any = (deep: number): Tree => { const l = [every(deep)]; while (w[at] === 'OR') { at++; l.push(every(deep)) } return joined('or', l) }, every = (deep: number): Tree => { const l = [one(deep)]; while (w[at] === 'AND') { at++; l.push(one(deep)) } return joined('and', l) }
  const one = (deep: number): Tree => {
    if (deep > 12) wrong('Those are too many brackets inside each other'); const x = w[at++]; if (x === undefined) return wrong('Something is missing at the end')
    if (x === 'NOT') return { not: one(deep + 1) }
    if (x === '(') { const v = any(deep + 1); if (w[at++] !== ')') wrong('A closing bracket is missing'); return v }
    if ([')', 'AND', 'OR'].includes(x)) wrong(`A letter is missing before \`${x.toLowerCase()}\``)
    const i = Array.from({ length: count }, (_, k) => letter(k)).indexOf(x); if (i < 0) wrong(count ? `There is no condition ${x}. The last one is ${letter(count - 1)}` : 'Add a condition first'); used.add(i); return i
  }
  try { const t = any(0); if (w[at]) return w[at] === ')' ? 'There is one closing bracket too many' : `Write \`and\` or \`or\` before \`${w[at]}\``; const left = Array.from({ length: count }, (_, i) => i).find((i) => !used.has(i)); return left !== undefined ? `Condition ${letter(left)} isn't used in \`${logic}\`` : typeof t === 'object' && 'op' in t ? t : { op: 'and', of: [t] } } catch (e) { return (e as Error).message }
}
/** Takes condition `i` out; those after it move up, and brackets around nothing go. */
export function without(b: Built, i: number): Built {
  const cut = (t: Tree): Tree | null => { if (typeof t === 'number') return t === i ? null : t > i ? t - 1 : t; if ('not' in t) { const x = cut(t.not); return x === null ? null : { not: x } } const of = t.of.map(cut).filter((x): x is Tree => x !== null); return of.length ? { ...t, of } : null }
  return { conds: b.conds.filter((_, k) => k !== i), tree: (cut(b.tree) as Bracket | null) ?? { op: b.tree.op, of: [] } }
}
/** Whether rows and boxes can show it: brackets one level deep and no `not`. */
export const simple = (t: Bracket) => t.of.every((x) => typeof x === 'number' || ('op' in x && x.of.every((y) => typeof y === 'number')))
export const both = (...fs: (Filter | null | undefined)[]): Filter => { const ok = fs.filter((f): f is Filter => !!f && Object.keys(f).length > 0); return ok.length > 1 ? { and: ok } : ok[0] ?? {} }
export const OPS: Record<FieldKind, [Op, string][]> = {
  text: [['contains', 'contains'], ['not_contains', "doesn't contain"], ['eq', 'is'], ['ne', 'is not'], ['starts_with', 'starts with'], ['in', 'is one of'], ['empty', 'is empty'], ['not_empty', 'is not empty']],
  number: [['eq', '='], ['ne', '≠'], ['gt', '>'], ['gte', '≥'], ['lt', '<'], ['lte', '≤'], ['between', 'between'], ['empty', 'is empty'], ['not_empty', 'is not empty']],
  date: [['within', 'is in'], ['eq', 'is'], ['lt', 'is before'], ['gt', 'is after'], ['lte', 'is on or before'], ['gte', 'is on or after'], ['between', 'between'], ['ne', 'is not'], ['empty', 'is empty'], ['not_empty', 'is not empty']],
  bool: [['eq', 'is']], option: [['in', 'is any of'], ['not_in', 'is none of'], ['empty', 'is empty'], ['not_empty', 'is not empty']], user: [['in', 'is any of'], ['not_in', 'is none of'], ['empty', 'is empty'], ['not_empty', 'is not empty']],
  ref: [['eq', 'is'], ['ne', 'is not'], ['empty', 'is empty'], ['not_empty', 'is not empty']], list: [['contains', 'includes'], ['not_contains', "doesn't include"], ['empty', 'is empty'], ['not_empty', 'is not empty']],
}
export const WITHIN: [string, unknown, string][] = [['today', 'today', 'today'], ['overdue', 'overdue', 'the past'], ['tomorrow', 'tomorrow', 'tomorrow'], ['yesterday', 'yesterday', 'yesterday'], ['this_week', 'this_week', 'this week'], ['next_week', 'next_week', 'next week'], ['last_week', 'last_week', 'last week'], ['this_month', 'this_month', 'this month'], ['next_month', 'next_month', 'next month'], ['last_month', 'last_month', 'last month'], ['this_year', 'this_year', 'this year'], ['last_year', 'last_year', 'last year'], ['next_year', 'next_year', 'next year'], ['this_quarter', 'this_quarter', 'this quarter'], ['last_quarter', 'last_quarter', 'last quarter'], ['next_quarter', 'next_quarter', 'next quarter'], ['next_7', { next_days: 7 }, 'the next 7 days'], ['next_30', { next_days: 30 }, 'the next 30 days'], ['last_7', { last_days: 7 }, 'the last 7 days'], ['last_30', { last_days: 30 }, 'the last 30 days'], ['last_90', { last_days: 90 }, 'the last 90 days']]
export const withinKey = (v: unknown) => WITHIN.find(([, x]) => JSON.stringify(x) === JSON.stringify(v))?.[0] ?? null
