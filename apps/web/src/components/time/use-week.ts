'use client'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { api, qs, type Row } from '@/lib/api'
import type { Target } from './target-line'
import { planEdit, rowKey, type GridRow, type Named, type Policy } from '@/lib/timesheet'

export type Week = { target?: Target; user_id: string; start: string; end: string; rows: GridRow[]; totals: Record<string, number>; timesheet: Row | null; locked_until: string | null; days: { date: string; contract: number; expected: number; holiday: string | null; off: boolean; blocked: string | null }[]; minutes: number; expected_minutes: number; issues: Row[]; suggestions: { minutes: number }[]; policy: Policy & { period: 'week' | 'month' }; open: { total: number; more: number; hidden: number; projects: NonNullable<Named>[]; clients: NonNullable<Named>[] } | null }
const key = (user: string, start: string, all: boolean) => ['time_entries', 'week', user, start, all]
/** `all`: every row there is work on, not only the first ones and those that aren't hidden. */
export const useWeek = (user: string, start: string, all = false) => useQuery({ queryKey: key(user, start, all), enabled: !!user, placeholderData: (old, q) => (q?.queryKey[2] === user && q.queryKey[3] === start ? old : undefined), queryFn: () => api.get<Week>(`/time/week${qs({ user_id: user, start, ...(all && { all }) })}`) })
/** What an entry becomes when nothing more is said. `type`: an id, `none`, or undefined for the type last used on it. */
export type Defaults = { project: { id: string; name: string; billing: string } | null; work_type: Named; billable: boolean; billable_why: string; policy: Policy; can_finish: boolean }
export const useDefaults = (q: { user?: string; item?: string | null; project?: string | null; type?: string | null }, on = true) => useQuery({ queryKey: ['time_entries', 'defaults', q], enabled: on, staleTime: 30_000, placeholderData: (old, was) => { const w = was?.queryKey[2] as typeof q | undefined; return w && w.item === q.item && w.project === q.project && w.user === q.user ? old : undefined }, meta: { quiet: true }, queryFn: () => api.get<Defaults>(`/time/defaults${qs({ user_id: q.user, item_id: q.item ?? undefined, project_id: q.project ?? undefined, work_type_id: q.type ?? undefined })}`) })
export const AFFECTED = ['time_entries', 'timesheets', 'projects', 'reports', 'planner', 'retainers', 'calendar', 'suggestions']
/** Writes one cell. The grid shows the new value at once and is corrected if the server refuses. */
export function useCell(user: string, start: string, all: boolean) {
  const qc = useQueryClient(); const k = key(user, start, all)
  return useMutation({
    scope: { id: `cells-${user}` }, // One at a time: the server answers each with the state the next one builds on.
    mutationFn: async ({ row, day, minutes }: { row: GridRow; day: string; minutes: number }) => {
      const cell = (await api.get<Week>(`/time/week${qs({ user_id: user, start, open: false })}`)).rows.find((r) => rowKey(r) === rowKey(row))?.days[day]; const p = planEdit(cell, minutes)
      if (!p) throw new Error('This cell has several entries. Open it to change one of them.')
      if (p.do === 'create') await api.post('/r/time_entries', { user_id: user, date: day, minutes: p.minutes, ...(row.item && { item_id: row.item.id }), ...(row.project && { project_id: row.project.id }), ...(row.work_type && { work_type_id: row.work_type.id }) })
      else if (p.do === 'update') await api.patch(`/r/time_entries/${p.id}`, { minutes: p.minutes }); else if (p.do === 'delete') await api.del(`/r/time_entries/${p.id}`)
    },
    onMutate: async ({ row, day, minutes }) => { await qc.cancelQueries({ queryKey: k }); qc.setQueryData<Week>(k, (w) => { if (!w) return w; const id = rowKey(row), has = w.rows.some((r) => rowKey(r) === id); const set = (r: GridRow): GridRow => ({ ...r, days: { ...r.days, [day]: { minutes, entry_ids: r.days[day]?.entry_ids ?? [] } } }); return { ...w, rows: has ? w.rows.map((r) => (rowKey(r) === id ? set(r) : r)) : [...w.rows, set({ ...row, days: {} })] } }) },
    onSettled: () => { if (qc.isMutating({ predicate: (m) => m.options.scope?.id === `cells-${user}` }) <= 1) for (const x of AFFECTED) void qc.invalidateQueries({ queryKey: [x] }) },
  })
}
/** The person's own time zone, which may not be the one of this device. */
export const useZone = () => useQuery({ queryKey: ['time_policies', 'mine'], staleTime: 60_000, queryFn: () => api.get<{ timezone: string }>('/time/policy') }).data?.timezone ?? Intl.DateTimeFormat().resolvedOptions().timeZone
