import { addDays, parseISO } from 'date-fns'
import { iso } from './format'
export type Named = { id: string; name: string } | null
export type Cell = { minutes: number; entry_ids: string[] }
export type GridRow = { item: Named; project: Named; work_type: Named; days: Record<string, Cell> }
/** First day of the week holding `d`. weekStart follows the org setting: 1 = Monday … 7 or 0 = Sunday. */
export function weekOf(d: Date | string, weekStart = 1): string { const x = typeof d === 'string' ? parseISO(d) : d; return iso(addDays(x, -((x.getDay() - (weekStart % 7) + 7) % 7))) }
export const weekDays = (start: string) => Array.from({ length: 7 }, (_, i) => iso(addDays(parseISO(start), i)))
export const rowKey = (r: Pick<GridRow, 'item' | 'project' | 'work_type'>) => [r.item?.id, r.project?.id, r.work_type?.id].map((x) => x ?? '-').join('|')
export const rowTotal = (r: GridRow) => Object.values(r.days).reduce((s, c) => s + c.minutes, 0)
export const dayTotal = (rows: GridRow[], d: string) => rows.reduce((s, r) => s + (r.days[d]?.minutes ?? 0), 0)
/** Rows the person has added locally sit after saved ones until they hold time. */
export function mergeRows(saved: GridRow[], added: GridRow[]): GridRow[] { const have = new Set(saved.map(rowKey)); return [...saved, ...added.filter((r) => !have.has(rowKey(r)))] }
/** Last week's rows without their hours: copying structure is safe, copying hours would invent work. */
export const rowsOnly = (rows: GridRow[]): GridRow[] => rows.filter((r) => rowTotal(r) > 0).map((r) => ({ ...r, days: {} }))
export type CellEdit = { do: 'none' } | { do: 'create'; minutes: number } | { do: 'update'; id: string; minutes: number } | { do: 'delete'; id: string }
/** Turns a typed total into the write it needs. Cells holding several entries only grow here; shrinking one needs the entry list. */
export function planEdit(c: Cell | undefined, minutes: number): CellEdit | null {
  const ids = c?.entry_ids ?? []; if (minutes === (c?.minutes ?? 0)) return { do: 'none' }
  if (!ids.length) return { do: 'create', minutes }
  if (ids.length === 1) return minutes === 0 ? { do: 'delete', id: ids[0]! } : { do: 'update', id: ids[0]!, minutes }
  return minutes > c!.minutes ? { do: 'create', minutes: minutes - c!.minutes } : null
}
