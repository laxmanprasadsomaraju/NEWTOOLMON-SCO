'use client'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { api, qs, type Row } from '@/lib/api'
import { planEdit, rowKey, type GridRow } from '@/lib/timesheet'

export type Week = { user_id: string; start: string; end: string; rows: GridRow[]; totals: Record<string, number>; timesheet: Row | null; locked_until: string | null; days: { date: string; contract: number; expected: number; holiday: string | null; off: boolean; blocked: string | null }[]; minutes: number; expected_minutes: number; issues: Row[]; suggestions: { minutes: number }[]; policy: { period: 'week' | 'month' } }
const key = (user: string, start: string) => ['time_entries', 'week', user, start]
export const useWeek = (user: string, start: string) => useQuery({ queryKey: key(user, start), enabled: !!user, queryFn: () => api.get<Week>(`/time/week${qs({ user_id: user, start })}`) })
export const AFFECTED = ['time_entries', 'timesheets', 'projects', 'reports', 'planner', 'retainers', 'calendar', 'suggestions']
/** Writes one cell. The grid shows the new value at once and is corrected if the server refuses. */
export function useCell(user: string, start: string) {
  const qc = useQueryClient(); const k = key(user, start)
  return useMutation({
    scope: { id: `cells-${user}` }, // One at a time: the server answers each with the state the next one builds on.
    mutationFn: async ({ row, day, minutes }: { row: GridRow; day: string; minutes: number }) => {
      const cell = (await api.get<Week>(`/time/week${qs({ user_id: user, start })}`)).rows.find((r) => rowKey(r) === rowKey(row))?.days[day]; const p = planEdit(cell, minutes)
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
