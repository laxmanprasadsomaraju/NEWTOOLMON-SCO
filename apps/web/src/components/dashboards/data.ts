'use client'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { addDays, endOfMonth, startOfMonth, startOfWeek } from 'date-fns'
import { api, qs, type Page, type Row } from '@/lib/api'
import { useList, useMe, useResource } from '@/lib/data'
import { boardIdOf, useFields } from '@/lib/fields'
import { both } from '@/lib/filters'
import { iso } from '@/lib/format'
import { rowsOf } from '@/lib/rows'
import { dashFilter, defaultDate, missing, previous, rangeOf, WIDGETS, type DashFilters, type Range, type Result, type Widget } from '@/lib/widgets'

export type Draft = Pick<Widget, 'type' | 'title' | 'settings'>
export async function fetchRecords(source: string, p: { filter?: object; sort?: string; limit?: number; offset?: number }): Promise<Page> {
  const board = boardIdOf(source)
  if (!board) return api.get<Page>(`/r/${source}${qs(p)}`)
  return api.post<Page>(`/boards/${board}/items/query`, { filter: p.filter, limit: p.limit, offset: p.offset, sort: p.sort ? p.sort.split(',').map((s) => ({ field: s.replace(/^-/, ''), desc: s.startsWith('-') })) : undefined })
}
/** Loads what a widget shows, with the dashboard's filters applied wherever its source has a field for them. */
export function useWidgetData(w: Draft, filters: DashFilters, month: Date) {
  const s = w.settings, shape = WIDGETS[w.type]?.shape, source = shape === 'records' ? s.source : shape === 'measure' && !s.metric ? s.query?.source : undefined
  const fields = useFields(source), res = useResource(source && !source.startsWith('board:') ? source : ''), org = useMe().data?.org, week = (org?.week_start ?? 1) as 1
  const range = rangeOf(filters, new Date(), week), need = missing(w.type, s); const { filter, skipped } = dashFilter(filters, range, fields, s, source)
  // A metric without a date can't be limited to a period; the tile then says so instead of failing.
  const metric = useList('metrics', { limit: 500 }, !!s.metric).data?.data.find((m) => m.key === s.metric), undated = !!s.metric && !!metric && !metric.measure?.date_field; const reads = !['text', 'url', 'date'].includes(shape); const ready = !need && reads && (!source || fields.length > 0); const mKey = w.type === 'calendar' ? iso(startOfMonth(month)) : null
  const span: Range = range ?? { from: iso(startOfWeek(new Date(), { weekStartsOn: week })), to: iso(addDays(startOfWeek(new Date(), { weekStartsOn: week }), 13)) }
  const measure = (r: Range | null): Promise<unknown> => s.metric ? api.get(`/metrics/${encodeURIComponent(s.metric)}/value${qs({ group_by: s.metric_group, ...(undated ? {} : r) })}`) : api.post<Result>('/query', { ...s.query, filter: both(s.query!.filter, dashFilter(filters, r, fields, s, source).filter) })
  const head = source ? (boardIdOf(source) ? ['board', boardIdOf(source)] : [source]) : shape === 'board' || shape === 'board?' ? ['board', s.board_id ?? 'all'] : [shape === 'goal' ? 'goals' : shape === 'planner' ? 'bookings' : shape === 'report' ? 'reports' : 'metrics']
  const q = useQuery({
    queryKey: [...head, 'widget', w.type, s, filters, mKey, undated], enabled: ready, placeholderData: keepPreviousData, staleTime: 60_000,
    queryFn: async (): Promise<{ data: unknown; prev?: unknown }> => {
      switch (shape) {
        case 'measure': { const [data, prev] = await Promise.all([measure(range), s.compare && range && w.type === 'number' ? measure(previous(range)) : undefined]); return { data, prev } }
        case 'records': { const d = s.date_field ?? defaultDate(fields), cal = w.type === 'calendar'; const inMonth = cal && d ? { field: d, op: 'between' as const, value: [iso(addDays(startOfMonth(month), -7)), iso(addDays(endOfMonth(month), 7))] } : null; return { data: await fetchRecords(s.source!, { filter: both(s.filter, cal ? dashFilter(filters, null, fields, s, source).filter : filter, inMonth), sort: s.sort, limit: cal ? 500 : s.limit ?? 50 }) } }
        case 'report': return { data: await api.get(`/reports/${s.report!.name}${qs({ ...range, group_by: s.report!.group_by, project_id: filters.project_id, user_id: filters.users?.length === 1 ? filters.users[0] : undefined })}`) }
        case 'goal': { const [goal, krs] = await Promise.all([api.get<Row>(`/r/goals/${s.goal_id}`), api.get<Page>(`/r/key_results${qs({ filter: { field: 'goal_id', op: 'eq', value: s.goal_id } })}`)]); return { data: { goal, key_results: krs.data } } }
        case 'board': return { data: await api.get(`/boards/${s.board_id}/schedule`) }
        case 'board?': return { data: rowsOf(await api.get<Row[]>(`/events${qs({ board_id: s.board_id, limit: 40 })}`)) }
        default: return { data: await api.get(`/planner${qs(span)}`) }
      }
    },
  })
  return { ...q, need, reads, fields, titleKey: res?.title, skipped: s.metric ? [...(undated && range ? ['period'] : []), ...(filters.users?.length ? ['person'] : []), ...(filters.project_id ? ['project'] : [])] : source ? skipped : shape === 'report' && (filters.users?.length ?? 0) > 1 ? ['person'] : [] }
}
