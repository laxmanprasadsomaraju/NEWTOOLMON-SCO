/** What a reader does with a table: search, narrow columns, order by several, group with subtotals, hide and pin. The engine does the same for files (`crates/charts/src/arrange.rs`). */
export type ColumnFilter = { /** Values as written; null is an empty cell. */ any?: (string | number | null)[]; from?: string | number; to?: string | number; /** Words it contains, or doesn't. */ has?: string; not?: string }
export type TableView = { q?: string; /** Keys, `-` in front for largest first; the first one counts most. */ sort?: string[]; group?: string; /** Columns that stay in sight at the left. */ pin?: number; hide?: string[]; filters?: Record<string, ColumnFilter> }
export type Part = { title: string | null; rows: number[] }

/** Words by letters, runs of digits by their size: "Phase 9" before "Phase 10". */
export function byName(a: string, b: string): number {
  const x = [...a.toLowerCase()], y = [...b.toLowerCase()], dig = (c: string | undefined) => c !== undefined && c >= '0' && c <= '9'; let i = 0, j = 0
  const run = (s: string[], k: number) => { const from = k; while (dig(s[k])) k++; return [s.slice(from, k).join('').replace(/^0+/, ''), k] as const }
  while (i < x.length && j < y.length) {
    if (dig(x[i]) && dig(y[j])) { const [p, m] = run(x, i), [q, n] = run(y, j); if (p.length !== q.length) return p.length - q.length; if (p !== q) return p < q ? -1 : 1; i = m; j = n }
    else { const d = x[i]!.codePointAt(0)! - y[j]!.codePointAt(0)!; if (d) return d; i++; j++ }
  }
  return x.length - i - (y.length - j)
}
const empty = (v: unknown) => v === null || v === undefined || v === '', numberOf = (v: unknown) => { const n = typeof v === 'number' ? v : typeof v === 'string' && v.trim() ? Number(v) : NaN; return Number.isNaN(n) ? null : n }
function fits(f: ColumnFilter, v: unknown, text: string, numeric: boolean): boolean {
  if (f.any?.length && !f.any.some((x) => (x === null ? empty(v) : !empty(v) && (String(x) === text || String(x) === String(v))))) return false
  const low = text.toLowerCase(); if ((f.has?.trim() && !low.includes(f.has.trim().toLowerCase())) || (f.not?.trim() && low.includes(f.not.trim().toLowerCase()))) return false
  if (empty(f.from) && empty(f.to)) return true; if (empty(v)) return false
  if (numeric) { const n = numberOf(v), a = numberOf(f.from), z = numberOf(f.to); return n !== null && (a === null || n >= a) && (z === null || n <= z) }
  // Periods and days compare as far as both are written: March 2026 lies within 1 March to 31 March.
  const s = String(v), cut = (x: unknown) => { const t = String(x), n = Math.min(t.length, s.length); return [s.slice(0, n), t.slice(0, n)] as const }
  if (!empty(f.from)) { const [a, b] = cut(f.from); if (a < b) return false } if (!empty(f.to)) { const [a, b] = cut(f.to); if (a > b) return false } return true
}
/** Which rows stay, in which order, in which groups. `val` is a cell as it compares, `say` as it reads. */
export function arrange(cols: { key: string; numeric?: boolean }[], n: number, val: (key: string, row: number) => unknown, say: (key: string, row: number) => string, t: TableView): Part[] {
  const by = new Map(cols.map((c) => [c.key, !!c.numeric])), words = (t.q ?? '').toLowerCase().split(/\s+/).filter(Boolean), wants = Object.entries(t.filters ?? {}).filter(([k]) => by.has(k))
  const rows = Array.from({ length: n }, (_, i) => i).filter((i) => { if (words.length) { const all = cols.map((c) => say(c.key, i).toLowerCase()).join('\n'); if (!words.every((w) => all.includes(w))) return false } return wants.every(([k, f]) => fits(f, val(k, i), say(k, i), by.get(k)!)) })
  const sort = (t.sort ?? []).map((s) => (s.startsWith('-') ? { k: s.slice(1), down: true } : { k: s, down: false })).filter((s) => by.has(s.k))
  if (sort.length) rows.sort((a, b) => { for (const { k, down } of sort) { const x = val(k, a), y = val(k, b), e = empty(x), f = empty(y); if (e && f) continue; if (e) return 1; if (f) return -1; const o = by.get(k) ? (numberOf(x) ?? 0) - (numberOf(y) ?? 0) : byName(String(x), String(y)); if (o) return down ? -o : o } return a - b })
  if (!t.group || !by.has(t.group)) return [{ title: null, rows }]
  const out = new Map<string, number[]>(); for (const i of rows) { const s = say(t.group, i) || 'None'; const l = out.get(s); if (l) l.push(i); else out.set(s, [i]) } return [...out].map(([title, rows]) => ({ title, rows }))
}
export const narrows = (t: TableView) => !!t.q?.trim() || Object.values(t.filters ?? {}).some((f) => f.any?.length || f.has?.trim() || f.not?.trim() || !empty(f.from) || !empty(f.to))
/** Without what says nothing, so an untouched table keeps nothing. */
export function tidy(t: TableView): TableView | undefined {
  const filters = Object.fromEntries(Object.entries(t.filters ?? {}).map(([k, f]) => [k, { ...(f.any?.length && { any: f.any }), ...(f.has?.trim() && { has: f.has }), ...(f.not?.trim() && { not: f.not }), ...(!empty(f.from) && { from: f.from }), ...(!empty(f.to) && { to: f.to }) }] as const).filter(([, f]) => Object.keys(f).length))
  const o: TableView = { ...(t.q?.trim() && { q: t.q }), ...(t.sort?.length && { sort: t.sort }), ...(t.group && { group: t.group }), ...(t.pin && { pin: t.pin }), ...(t.hide?.length && { hide: t.hide }), ...(Object.keys(filters).length && { filters }) }; return Object.keys(o).length ? o : undefined
}
