'use client'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { api, qs, type Row } from '@/lib/api'
import { useAction, useMe } from '@/lib/data'
import { days, type Block, type Calendar, type Suggestion } from '@/lib/calendar'
import { dragSpan } from '@/lib/planner'

/** What a change to anybody's time can touch. */
export const TOUCHED = ['calendar', 'time_entries', 'timesheets', 'activities', 'bookings', 'planner', 'time_off', 'time_blocks', 'reports', 'projects', 'suggestions', 'my-tasks', 'bookable_resources']
export const useCalendar = (p: { from: string; to: string; user_ids?: string; team_id?: string; layers?: string; team_time_off?: boolean }, enabled = true) => useQuery({ queryKey: ['calendar', p], enabled, placeholderData: keepPreviousData, refetchInterval: 120_000, queryFn: () => api.get<Calendar>(`/calendar${qs(p)}`) })
export const useSuggestions = (from: string, to: string, enabled = true) => useQuery({ queryKey: ['suggestions', from, to], enabled, queryFn: () => api.get<{ data: Suggestion[] }>(`/time/suggestions${qs({ from, to })}`).then((r) => r.data) })
/** An open task of mine; `planned_*` is time ahead. */
export type Task = { id: string; key: string; name: string; board_name: string; url: string; due: string | null; overdue: boolean; can_set_due: boolean; planned_date: string | null; planned_start: string | null; planned_minutes: number }
export const useTasks = (enabled = true) => useQuery({ queryKey: ['my-tasks'], enabled, queryFn: () => api.get<{ data: Task[]; unplanned: number }>('/time/tasks') })
export type Prefs = { /** Whether my open tasks stand beside the calendar. */ tasks?: boolean; /** Connected calendars that are hidden for now. */ hidden?: string[]; /** Show when colleagues are away. */ away?: boolean; off: string[]; zone2?: string | null }
export function usePrefs(): [Prefs, (p: Partial<Prefs>) => void] {
  const saved = (useMe().data?.user.settings?.calendar ?? {}) as Partial<Prefs>; const [now, setNow] = useState<Partial<Prefs>>({}); const save = useAction((v: Prefs) => api.patch('/auth/me', { settings: { calendar: v } }), ['me'], true); const v: Prefs = { off: [], ...saved, ...now }
  return [v, (p) => { const next = { ...v, ...p }; setNow(next); save.mutate(next) }]
}
export type Source = { id: string; name: string; color: string; account: string | null; last_error: string | null; enabled: boolean }
export const useSources = () => useQuery({ queryKey: ['calendar_sources'], queryFn: () => api.get<{ data: Source[] }>('/calendar/sources').then((r) => r.data) })
export type Hit = { id: string; kind: string; title: string; start: string | null; date: string; color: string | null; with: string | null }
export const useSearch = (q: string) => useQuery({ queryKey: ['calendar', 'search', q], enabled: q.length > 1, placeholderData: keepPreviousData, queryFn: () => api.get<{ data: Hit[] }>(`/calendar/search${qs({ q })}`).then((r) => r.data) })
/** The time, to the minute. */
export function useNow() { const [now, set] = useState(() => new Date()); useEffect(() => { const i = setInterval(() => set(new Date()), 30_000); return () => clearInterval(i) }, []); return now }

/** Whether it can be dragged. Items on boards are changed where they live. */
export const movable = (b: Block) => !!b.editable && ((b.kind === 'time' || b.kind === 'planned') && !b.untimed || b.kind === 'meeting' && !b.all_day || b.kind === 'task' && !!b.activity_kind)
export const stretchable = (b: Block) => !!b.editable && !!b.all_day && (b.kind === 'booking' || b.kind === 'block')
export function useMove() {
  return useAction(async ({ b, start, end, by, how }: { b: Block; start?: Date; end?: Date; by?: number; how?: 'move' | 'start' | 'end' }): Promise<Row> => {
    if (start && end) { const x = { start: start.toISOString(), end: end.toISOString() }; return b.kind === 'time' || b.kind === 'planned' ? api.patch(`/r/time_entries/${b.row_id}`, { started_at: x.start, ended_at: x.end }) : api.patch(`/r/activities/${b.row_id}`, { starts_at: x.start, ends_at: x.end }) }
    return api.patch(`/r/${b.kind === 'booking' ? 'bookings' : 'time_blocks'}/${b.row_id}`, dragSpan(days(b), how ?? 'move', by ?? 0))
  }, TOUCHED)
}
export const useLog = () => useAction((v: { entries: object[] }) => api.post<{ logged: Row[]; skipped: { reason: string }[] }>('/time/log', v), TOUCHED)
export const useSkip = () => useAction((v: { origins: string[]; undo?: boolean }) => api.post('/time/skip', v), TOUCHED)
