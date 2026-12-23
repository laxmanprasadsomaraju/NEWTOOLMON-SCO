import { countConds, matches, resolveMe } from '@/lib/boards/filters'
import type { ColorRule, Column, Item } from '@/lib/boards/types'
/** First matching rule wins. Rules without a finished condition colour nothing rather than everything. */
export function makeColorer(rules: ColorRule[] | undefined, columns: Column[], me?: string) {
  const live = (rules ?? []).filter((r) => countConds(r.filter)).map((r) => ({ ...r, filter: me ? resolveMe(r.filter, me) : r.filter })), map = new Map(columns.map((c) => [c.key, c]))
  if (!live.length) return null
  return (i: Item) => { let row: string | undefined; const cells: Record<string, string> = {}; for (const r of live) { if (r.scope === 'row' ? row : !r.column || cells[r.column]) continue; if (matches(i, r.filter, map)) { if (r.scope === 'row') row = r.color; else cells[r.column!] = r.color } } return { row, cells } }
}
export type Colorer = ReturnType<typeof makeColorer>
