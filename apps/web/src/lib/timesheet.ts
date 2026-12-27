import { addDays, parseISO } from 'date-fns'
import { iso } from './format'
export type Named = { id: string; name: string } | null
export type Cell = { minutes: number; entry_ids: string[] }
/** What is known of the task or project of a row. Rows without hours are there because of `why`. */
export type RowInfo = { client?: Named; why?: ('assigned' | 'booked' | 'member' | 'recent')[]; due?: string | null; overdue?: boolean; done?: boolean; can_finish?: boolean; planned_minutes?: number | null; logged_minutes?: number | null; my_minutes?: number | null; left_minutes?: number | null; booked_minutes?: number | null; tentative?: boolean; hidden?: boolean; url?: string | null }
export type GridRow = { item: Named; project: Named; work_type: Named; days: Record<string, Cell> } & RowInfo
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

export type GroupBy = 'project' | 'client' | 'type' | 'none'
export type TimesheetSettings = { group?: GroupBy; project?: string | null; client?: string | null; hidden?: string[] }
/** What hiding a row remembers: its task, else its project. */
export const hideKey = (r: GridRow) => r.item?.id ?? r.project?.id ?? null
export function findRows(rows: GridRow[], f: { q?: string; project?: string | null; client?: string | null }): GridRow[] {
  const words = (f.q ?? '').toLowerCase().split(/\s+/).filter(Boolean)
  return rows.filter((r) => { const text = [r.item?.name, r.project?.name, r.client?.name, r.work_type?.name].join(' ').toLowerCase(); return (!f.project || r.project?.id === f.project) && (!f.client || r.client?.id === f.client) && words.every((w) => text.includes(w)) })
}
export type Group = { key: string; name: string; hint?: string; rows: GridRow[] }
/** Rows under what they belong to, in the order they first appear; those without one come last. */
export function groupRows(rows: GridRow[], by: GroupBy): Group[] {
  if (by === 'none') return [{ key: '', name: '', rows }]
  const none = { project: 'No project', client: 'No client', type: 'No type of work' }[by], out = new Map<string, Group>()
  for (const r of rows) { const of = by === 'project' ? r.project : by === 'client' ? r.client : r.work_type, key = of?.id ?? ''; const g = out.get(key) ?? { key, name: of?.name ?? none, hint: by === 'project' ? r.client?.name : undefined, rows: [] }; g.rows.push(r); out.set(key, g) }
  return [...out.values()].sort((a, b) => Number(!a.key) - Number(!b.key)).map((g) => ({ ...g, rows: [...g.rows].sort((a, b) => Number(!a.item) - Number(!b.item)) }))
}
export type Policy = { require: string[]; round_to: number; round_how: 'nearest' | 'up' | 'down'; min_minutes: number; max_day_minutes: number | null }
/** What the server will make of a duration, so that it can be said before saving. */
export function rounded(p: Pick<Policy, 'round_to' | 'round_how' | 'min_minutes'>, minutes: number): number {
  if (minutes <= 0) return minutes
  const n = Math.max(1, p.round_to), r = p.round_how === 'up' ? Math.ceil(minutes / n) * n : p.round_how === 'down' ? Math.floor(minutes / n) * n : Math.floor((2 * minutes + n) / (2 * n)) * n
  return Math.max(r, p.min_minutes, r === 0 ? n : 0)
}
export type Need = 'project' | 'item' | 'work_type' | 'note' | 'times'
/** What an entry still lacks by the rules. */
export const lacking = (p: Pick<Policy, 'require'>, has: Partial<Record<Need, unknown>>): Need[] => (p.require as Need[]).filter((k) => !has[k])

/** The day it is somewhere, as yyyy-mm-dd. */
export const dayIn = (tz: string, at = new Date()) => new Intl.DateTimeFormat('en-CA', { timeZone: tz, year: 'numeric', month: '2-digit', day: '2-digit' }).format(at)
