/** Parent/child rows as a tree. Rows whose parent is missing (or hidden from this person) become roots, so nothing disappears. */
export type Node<T> = { row: T; depth: number; children: Node<T>[] }
type R = { id: string; parent_id?: string | null }
export function buildTree<T extends R>(rows: T[]): Node<T>[] {
  const ids = new Set(rows.map((r) => r.id)), kids = new Map<string | null, T[]>(), seen = new Set<string>()
  for (const r of rows) { const p = r.parent_id && ids.has(r.parent_id) && r.parent_id !== r.id ? r.parent_id : null; kids.set(p, [...(kids.get(p) ?? []), r]) }
  const make = (r: T, depth: number): Node<T> => { seen.add(r.id); return { row: r, depth, children: (kids.get(r.id) ?? []).filter((c) => !seen.has(c.id)).map((c) => make(c, depth + 1)) } }
  const roots = (kids.get(null) ?? []).map((r) => make(r, 0))
  for (const r of rows) if (!seen.has(r.id)) roots.push(make(r, 0)) // a cycle has no root; surface it instead of hiding it
  return roots
}
/** Visible rows, top to bottom, honouring collapsed nodes. */
export const flatten = <T extends R>(nodes: Node<T>[], open: (id: string) => boolean): Node<T>[] => nodes.flatMap((n) => [n, ...(open(n.row.id) ? flatten(n.children, open) : [])])
export function isInside<T extends R>(rows: T[], id: string, ancestor: string): boolean {
  const by = new Map(rows.map((r) => [r.id, r])); const seen = new Set<string>(); let at: string | null | undefined = id
  while (at && !seen.has(at)) { if (at === ancestor) return true; seen.add(at); at = by.get(at)?.parent_id }
  return false
}
export type Drop = 'before' | 'after' | 'inside'
/** The `parent_id` and `position` that put `id` where it was dropped, or null when that would make it its own ancestor. */
export function dropTarget<T extends R & { position?: number }>(rows: T[], id: string, over: string, where: Drop): { parent_id: string | null; position: number } | null {
  const target = rows.find((r) => r.id === over)
  if (!target || isInside(rows, over, id)) return null
  const parent = where === 'inside' ? over : target.parent_id ?? null
  const sibs = rows.filter((r) => (r.parent_id ?? null) === parent && r.id !== id).sort((a, b) => (a.position ?? 0) - (b.position ?? 0))
  const pos = (r?: T) => r?.position ?? 0
  if (where === 'inside') return { parent_id: parent, position: sibs.length ? pos(sibs.at(-1)) + 1 : 1 }
  const i = sibs.findIndex((r) => r.id === over), before = where === 'before' ? sibs[i - 1] : sibs[i], after = where === 'before' ? sibs[i] : sibs[i + 1]
  return { parent_id: parent, position: before && after ? (pos(before) + pos(after)) / 2 : before ? pos(before) + 1 : pos(after) - 1 }
}
