'use client'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { addDays, endOfMonth, startOfMonth, startOfWeek } from 'date-fns'
import { createContext, useContext } from 'react'
import type { TableView } from '@/lib/arrange'
import { api, qs, type Filter, type Page, type Row } from '@/lib/api'
import { useMe, useResource } from '@/lib/data'
import { asRows, type Ask, type Figure } from '@/lib/drill'
import { boardIdOf, useFields } from '@/lib/fields'
import type { Rule } from '@/lib/change'
import { iso } from '@/lib/format'
import { asked } from '@/lib/look'
import { rowsOf } from '@/lib/rows'
import { defaultDate, missing, rangeOf, USUAL, WIDGETS, type Control, type Cross, type DashFilters, type Range, type Records, type Result, type Widget } from '@/lib/widgets'

export type Draft = Pick<Widget, 'type' | 'title' | 'settings'> & { id?: string }
/** The dashboard a widget is on: its filters, and what a click in a chart may do there. */
export const OnDashboard = createContext<{ /** The saved report that is open, once it is kept as it stands. */ report?: string; /** Writes down what may be changed in the lines, while a report is being made. */ setChange?: (r: Rule | undefined) => void; /** Its id. The engine then holds locked filters. */ id?: string; /** Figures are off while it is being arranged. */ paused?: boolean; controls: Control[]; /** False outside a dashboard, such as in the report builder. */ on?: boolean; cross?: (c: Cross) => void; /** Keeps what was done with a widget's table. */ table?: (id: string, v: TableView | undefined) => void; /** Keeps how the records behind a figure are laid out; `all` for every chart on the same table. Missing for those who may only look. */ records?: { keep: (id: string | undefined, r: Records) => Promise<unknown>; all?: (source: string, r: Records) => Promise<unknown> } }>({ controls: USUAL })
export type Answer = { data: unknown; before?: Result & { totals?: Row }; trend?: { bucket: string; points: { at: string; value: number }[] }; ask?: Ask; slots?: unknown[]; filters?: { key: string; field?: string }[]; left_out?: string[] }
/** Loads what a widget shows. The engine applies the dashboard's filters and says which ones reached it. */
export function useWidgetData(w: Draft, filters: DashFilters, month: Date) {
  // How it looks doesn't change what is asked, so picking a colour loads nothing.
  const { look, ...rest } = w.settings, s = { ...rest, ...(asked(look) && { look: asked(look) }) } as typeof w.settings, shape = WIDGETS[w.type]?.shape, source = shape === 'records' ? s.source : shape === 'measure' && !s.metric ? s.query?.source : undefined, { controls, id, paused } = useContext(OnDashboard)
  const fields = useFields(source), res = useResource(source && !source.startsWith('board:') ? source : ''), org = useMe().data?.org, week = (org?.week_start ?? 1) as 1
  const range = rangeOf(filters, new Date(), week), need = missing(w.type, s), reads = !['text', 'url', 'date', 'picture'].includes(shape), cal = w.type === 'calendar', by = cal ? s.date_field ?? defaultDate(fields) : undefined, ready = !need && reads && (!cal || !!by), mKey = cal ? iso(startOfMonth(month)) : null
  const span: Range = range ?? { from: iso(startOfWeek(new Date(), { weekStartsOn: week })), to: iso(addDays(startOfWeek(new Date(), { weekStartsOn: week }), 13)) }
  const head = source ? (boardIdOf(source) ? ['board', boardIdOf(source)] : [source === 'tasks' ? 'board' : source]) : shape === 'board' || shape === 'board?' ? ['board', s.board_id ?? 'all'] : [shape === 'goal' ? 'goals' : shape === 'planner' ? 'bookings' : shape === 'report' ? 'reports' : 'metrics']
  // A chart that was clicked keeps showing everything, with the others narrowed around it.
  const { tables: _t, ...asks } = filters, own: DashFilters = w.id ? { ...asks, cross: filters.cross?.filter((c) => c.from !== w.id) } : asks
  const q = useQuery({
    queryKey: [...head, 'widget', w.type, s, own, controls, mKey], enabled: ready && !paused, placeholderData: keepPreviousData, staleTime: 60_000,
    queryFn: async (): Promise<Answer> => {
      const ask = (settings: object, f: DashFilters, within?: Filter) => api.post<Answer>('/dashboards/preview', { type: w.type, settings, filters: f, controls, within, ...(id && { dashboard_id: id, widget: w.id }) })
      switch (shape) {
        case 'measure': case 'report': return ask(s, own)
        case 'records': { const a = await ask(cal ? { ...s, date_field: by, limit: 500 } : { ...s, limit: s.limit ?? 50 }, cal ? { ...own, period: undefined } : own, cal ? { field: by!, op: 'between', value: [iso(addDays(startOfMonth(month), -7)), iso(addDays(endOfMonth(month), 7))] } : undefined), d = a.data as Pick<Figure, 'rows'> & { total: number }; return { ...a, data: { data: asRows(d.rows), total: d.total } } }
        case 'goal': { const [goal, krs] = await Promise.all([api.get<Row>(`/r/goals/${s.goal_id}`), api.get<Page>(`/r/key_results${qs({ filter: { field: 'goal_id', op: 'eq', value: s.goal_id } })}`)]); return { data: { goal, key_results: krs.data } } }
        case 'board': return { data: await api.get(`/boards/${s.board_id}/schedule`) }
        case 'board?': return { data: rowsOf(await api.get<Row[]>(`/events${qs({ board_id: s.board_id, limit: 40 })}`)) }
        default: return { data: await api.get(`/planner${qs(span)}`) }
      }
    },
  })
  const names = new Map([...controls.map((c) => [c.key, c.label] as const), ...(filters.cross ?? []).map((c) => [c.key, c.label] as const)])
  return { ...q, need, reads, paused: !!paused, fields, titleKey: res?.title, leftOut: !!q.data?.left_out?.length && q.data.left_out.every((k) => s.reach?.[k] === false), skipped: (q.data?.left_out ?? []).map((k) => (names.get(k) ?? k).toLowerCase()), applied: (q.data?.filters ?? []).map((f) => ({ label: names.get(f.key) ?? f.key, field: f.field })) }
}
