'use client'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { api, qs, type Row } from '@/lib/api'
import type { DayLoad } from '@/lib/planner'

export type Person = { user: { id: string; name: string; color: string; avatar_url: string | null; title: string | null }; role: { id: string; name: string } | null; skills: string[]; department: string | null; weekly_hours: number; days: Record<string, DayLoad>; bookings: Row[]; time_off: Row[] }
export type Plan = { from: string; to: string; people: Person[]; unassigned: Row[]; holidays: { date: string; name: string; region: string | null }[] }
export const usePlan = (from: string, to: string, enabled = true) => useQuery({ queryKey: ['planner', from, to], enabled, queryFn: () => api.get<Plan>(`/planner${qs({ from, to })}`), placeholderData: (p) => p })
const place = (p: Plan, b: Row): Plan => { const without = (l: Row[]) => l.filter((x) => x.id !== b.id); return { ...p, unassigned: b.user_id ? without(p.unassigned) : [...without(p.unassigned), b], people: p.people.map((x) => ({ ...x, bookings: x.user.id === b.user_id ? [...without(x.bookings), b] : without(x.bookings) })) } }
/** Saves a booking. Moving a bar shows at once; totals follow when the server has recalculated them. */
export function useBooking() {
  const qc = useQueryClient(); const done = () => { for (const k of ['planner', 'bookings', 'reports']) void qc.invalidateQueries({ queryKey: [k] }) }
  const save = useMutation({ mutationFn: ({ id, patch }: { id: string; patch: Partial<Row>; row: Row }) => api.patch<Row>(`/r/bookings/${id}`, patch), onMutate: async ({ row, patch }) => { await qc.cancelQueries({ queryKey: ['planner'] }); qc.setQueriesData<Plan>({ queryKey: ['planner'] }, (p) => p && place(p, { ...row, ...patch } as Row)) }, onSettled: done })
  return save
}
