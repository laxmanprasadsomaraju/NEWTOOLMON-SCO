/** Flattens groups, items and open subitems into the single list the virtual table draws. */
import { bucketsFor, groupKeys, isMultiGroup, NONE, type Bucket } from './cells'
import type { Column, Group, Item, Names } from './types'

export type Section = { key: string; label: string; color: string; value: unknown; group?: Group; items: Item[] }
export type TableRow =
  | { t: 'group'; key: string; s: Section; open: boolean } | { t: 'item'; key: string; s: Section; item: Item; index: number; open: boolean }
  | { t: 'subhead'; key: string; s: Section; parent: Item } | { t: 'sub'; key: string; s: Section; item: Item; parent: Item; index: number } | { t: 'addsub'; key: string; s: Section; parent: Item }
  | { t: 'add'; key: string; s: Section } | { t: 'foot'; key: string; s: Section } | { t: 'gap'; key: string; s: Section }
export type CellRow = Extract<TableRow, { t: 'item' | 'sub' }>
export const isCellRow = (r?: TableRow): r is CellRow => r?.t === 'item' || r?.t === 'sub'
export const ROW_H = { compact: 32, normal: 36, tall: 60 } as const
export const heightOf = (r: TableRow, h: number) => ({ group: 40, item: h, subhead: 30, sub: Math.min(h, 36), addsub: 32, add: 34, foot: 34, gap: 18 })[r.t]

/** Board groups, or one section per value of the grouping column. Items in no group keep a home at the end. */
export function sectionsOf(items: Item[], groups: Group[], by: Column | undefined, names: Names, filtering = false): Section[] {
  if (by) {
    const buckets: Bucket[] = bucketsFor(by, items, names, !filtering), map = new Map(buckets.map((b): [string, Section] => [b.key, { ...b, items: [] }])); for (const i of items) for (const k of groupKeys(by, i)) map.get(k)?.items.push(i)
    return [...map.values()].filter((s) => s.items.length || (s.key !== NONE && !filtering))
  }
  const map = new Map(groups.map((g): [string, Section] => [g.id, { key: g.id, label: g.name, color: g.color, value: g.id, group: g, items: [] }])), rest: Item[] = []
  for (const i of items) { const s = map.get(i.group_id ?? ''); if (s) s.items.push(i); else rest.push(i) }
  const all = [...map.values()].filter((s) => !filtering || s.items.length); return rest.length ? [...all, { key: NONE, label: 'No group', color: '#8b8d98', value: null, items: rest }] : all
}
export function flatten(sections: Section[], o: { closed: Set<string>; open: Set<string>; subs: Map<string, Item[]>; canAdd: boolean; canAddSub: boolean }): TableRow[] {
  const out: TableRow[] = []
  for (const s of sections) {
    const open = !o.closed.has(s.key); out.push({ t: 'group', key: `g|${s.key}`, s, open })
    if (open) {
      s.items.forEach((item, index) => {
        const isOpen = o.open.has(item.id), k = `${s.key}|${item.id}`; out.push({ t: 'item', key: k, s, item, index, open: isOpen }); if (!isOpen) return
        out.push({ t: 'subhead', key: `h|${k}`, s, parent: item }); (o.subs.get(item.id) ?? []).forEach((sub, j) => out.push({ t: 'sub', key: `${k}|${sub.id}`, s, item: sub, parent: item, index: j })); if (o.canAddSub) out.push({ t: 'addsub', key: `a|${k}`, s, parent: item })
      })
      if (o.canAdd) out.push({ t: 'add', key: `n|${s.key}`, s })
    }
    if (s.items.length) out.push({ t: 'foot', key: `f|${s.key}`, s })
    out.push({ t: 'gap', key: `x|${s.key}`, s })
  }
  return out
}
/** Cells a new item needs so it lands in the section it was added from. */
export const seedFor = (s: Section, by?: Column): { group_id?: string | null; cells?: Record<string, unknown> } => (by ? (s.key === NONE || s.value === null ? {} : { cells: { [by.key]: s.value } }) : { group_id: s.group?.id ?? null })
export const canDropIn = (by: Column | undefined) => !by || isMultiGroup(by) || !['formula', 'mirror', 'rollup', 'text'].includes(by.type)
