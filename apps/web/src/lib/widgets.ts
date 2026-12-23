import { addDays, addMonths, endOfMonth, endOfQuarter, endOfWeek, endOfYear, format, parseISO, startOfMonth, startOfQuarter, startOfWeek, startOfYear, subDays, subMonths, subQuarters } from 'date-fns'
import type { Filter, Row } from './api'
import type { FieldDef } from './fields'
import { both } from './filters'

export type Agg = 'count' | 'sum' | 'avg' | 'min' | 'max' | 'median' | 'count_distinct'
export type Bucket = 'day' | 'week' | 'month' | 'quarter' | 'year'
export type Query = { source: string; measure: { agg: Agg; field?: string }; group_by?: { field: string; bucket?: Bucket }[]; filter?: Filter; limit?: number; sort?: string }
export type Result = { columns: { key: string; label: string; format?: string }[]; rows: Record<string, unknown>[] }
export type Settings = { query?: Query; metric?: string; metric_group?: string; report?: { name?: string; group_by?: string; view?: 'table' | 'chart' }; board_id?: string; goal_id?: string; source?: string; filter?: Filter; sort?: string; columns?: string[]; limit?: number; format?: string; target?: number; max?: number; label?: string; date?: string; date_field?: string; person_field?: string; url?: string; content?: Record<string, unknown>; compare?: boolean; unit?: string }
export type Widget = Row & { dashboard_id: string; type: WidgetType; title: string; settings: Settings; x: number; y: number; w: number; h: number }
export type WidgetType = 'number' | 'bar' | 'line' | 'area' | 'pie' | 'donut' | 'stacked_bar' | 'battery' | 'table' | 'progress' | 'goal' | 'workload' | 'list' | 'text' | 'embed' | 'calendar' | 'gantt' | 'activity' | 'report' | 'funnel' | 'gauge' | 'countdown'
export type Shape = 'measure' | 'records' | 'report' | 'goal' | 'board' | 'board?' | 'planner' | 'text' | 'url' | 'date'
/** What each widget needs to be told, and how big it starts. `groups` = how many groupings it needs [min, max]. */
export const WIDGETS: Record<WidgetType, { label: string; hint: string; icon: string; kind: 'Numbers' | 'Charts' | 'Work' | 'Content'; shape: Shape; groups?: [number, number]; w: number; h: number; target?: boolean }> = {
  number: { label: 'Number', hint: 'One figure, with change over the period before', icon: 'hash', kind: 'Numbers', shape: 'measure', groups: [0, 0], w: 3, h: 2 },
  progress: { label: 'Progress', hint: 'A figure against its target', icon: 'loader', kind: 'Numbers', shape: 'measure', groups: [0, 0], w: 3, h: 2, target: true },
  gauge: { label: 'Gauge', hint: 'A figure on a dial', icon: 'gauge', kind: 'Numbers', shape: 'measure', groups: [0, 0], w: 3, h: 3, target: true },
  battery: { label: 'Battery', hint: 'Share of work in each status', icon: 'battery-medium', kind: 'Numbers', shape: 'measure', groups: [1, 1], w: 4, h: 2 },
  countdown: { label: 'Countdown', hint: 'Days left until a date', icon: 'hourglass', kind: 'Numbers', shape: 'date', w: 3, h: 2 },
  bar: { label: 'Bar chart', hint: 'Compare groups', icon: 'chart-column', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 6, h: 4 },
  stacked_bar: { label: 'Stacked bars', hint: 'Compare groups and what they are made of', icon: 'chart-column-stacked', kind: 'Charts', shape: 'measure', groups: [2, 2], w: 6, h: 4 },
  line: { label: 'Line chart', hint: 'A trend, or several side by side', icon: 'chart-line', kind: 'Charts', shape: 'measure', groups: [1, 2], w: 6, h: 4 },
  area: { label: 'Area chart', hint: 'A trend as volume', icon: 'chart-area', kind: 'Charts', shape: 'measure', groups: [1, 2], w: 6, h: 4 },
  pie: { label: 'Pie chart', hint: 'Parts of a whole', icon: 'chart-pie', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 4, h: 4 },
  donut: { label: 'Donut chart', hint: 'Parts of a whole', icon: 'circle-dashed', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 4, h: 4 },
  funnel: { label: 'Funnel', hint: 'How much is left at each step', icon: 'filter', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 5, h: 4 },
  table: { label: 'Summary table', hint: 'Totals by one or two groups', icon: 'table-2', kind: 'Charts', shape: 'measure', groups: [1, 2], w: 6, h: 4 },
  report: { label: 'Business report', hint: 'Utilisation, profitability, cash flow and more', icon: 'chart-no-axes-combined', kind: 'Charts', shape: 'report', w: 8, h: 5 },
  list: { label: 'Records', hint: 'Rows from a board or any record type', icon: 'list', kind: 'Work', shape: 'records', w: 6, h: 4 },
  calendar: { label: 'Calendar', hint: 'Dated records in a month', icon: 'calendar', kind: 'Work', shape: 'records', w: 6, h: 5 },
  gantt: { label: 'Timeline', hint: "A board's schedule and critical path", icon: 'chart-gantt', kind: 'Work', shape: 'board', w: 8, h: 5 },
  workload: { label: 'Workload', hint: 'Who has room and who has too much', icon: 'users', kind: 'Work', shape: 'planner', w: 6, h: 4 },
  goal: { label: 'Goal', hint: 'A goal and its key results', icon: 'target', kind: 'Work', shape: 'goal', w: 4, h: 3 },
  activity: { label: 'Activity', hint: 'What changed, as it happens', icon: 'activity', kind: 'Work', shape: 'board?', w: 4, h: 4 },
  text: { label: 'Text', hint: 'Notes, headings and links', icon: 'type', kind: 'Content', shape: 'text', w: 4, h: 3 },
  embed: { label: 'Embed', hint: 'Another web page', icon: 'app-window', kind: 'Content', shape: 'url', w: 6, h: 5 },
}
export const REPORTS = ['utilization', 'billable', 'profitability', 'wip', 'revenue-forecast', 'revenue-recognition', 'receivables-aging', 'cash-flow', 'sales-pipeline', 'sales-performance', 'quoted-vs-actual', 'supplier-costs', 'time', 'team-performance', 'targets', 'detailed-financial'] as const

// ── dashboard-wide filters ──
export type DashFilters = { period?: string; from?: string; to?: string; users?: string[]; project_id?: string }
export type Range = { from: string; to: string }
export const PERIODS: [string, string][] = [['this_week', 'This week'], ['last_week', 'Last week'], ['this_month', 'This month'], ['last_month', 'Last month'], ['this_quarter', 'This quarter'], ['last_quarter', 'Last quarter'], ['this_year', 'This year'], ['last_30', 'Last 30 days'], ['last_90', 'Last 90 days'], ['next_30', 'Next 30 days'], ['custom', 'Custom range']]
export function rangeOf(f: DashFilters, now = new Date(), weekStart: 0 | 1 | 2 | 3 | 4 | 5 | 6 = 1): Range | null {
  const d = (a: Date, b: Date): Range => ({ from: format(a, 'yyyy-MM-dd'), to: format(b, 'yyyy-MM-dd') }), w = { weekStartsOn: weekStart }
  switch (f.period) {
    case 'this_week': return d(startOfWeek(now, w), endOfWeek(now, w)); case 'last_week': return d(startOfWeek(subDays(now, 7), w), endOfWeek(subDays(now, 7), w))
    case 'this_month': return d(startOfMonth(now), endOfMonth(now)); case 'last_month': return d(startOfMonth(subMonths(now, 1)), endOfMonth(subMonths(now, 1)))
    case 'this_quarter': return d(startOfQuarter(now), endOfQuarter(now)); case 'last_quarter': return d(startOfQuarter(subQuarters(now, 1)), endOfQuarter(subQuarters(now, 1)))
    case 'this_year': return d(startOfYear(now), endOfYear(now)); case 'last_30': return d(subDays(now, 29), now); case 'last_90': return d(subDays(now, 89), now); case 'next_30': return d(now, addDays(now, 29))
    case 'custom': return f.from && f.to && f.from <= f.to ? { from: f.from, to: f.to } : null
    default: return null
  }
}
/** The same number of days immediately before, for "compared with". */
export function previous(r: Range): Range { const a = parseISO(r.from), days = Math.round((parseISO(r.to).getTime() - a.getTime()) / 864e5) + 1; return { from: format(subDays(a, days), 'yyyy-MM-dd'), to: format(subDays(a, 1), 'yyyy-MM-dd') } }
const DATE_FIRST = ['date', 'issue_date', 'starts_at', 'start_date', 'due_date', 'expected_close', 'due', 'timeline']
const dates = (fields: FieldDef[]) => fields.filter((f) => f.kind === 'date')
/** Best date for a source: its own business date if it has one, otherwise when the record was made. */
export const defaultDate = (fields: FieldDef[]) => DATE_FIRST.map((k) => dates(fields).find((f) => f.key === k)).find(Boolean)?.key ?? dates(fields).find((f) => !['created_at', 'updated_at', 'created_by'].includes(f.key))?.key ?? (fields.some((f) => f.key === 'created_at') ? 'created_at' : undefined)
export const defaultPerson = (fields: FieldDef[]) => { const u = fields.filter((f) => f.kind === 'user'); return (['assignee', 'user_id', 'owner_id', 'manager_id'].map((k) => u.find((f) => f.key === k)).find(Boolean) ?? u.find((f) => f.key !== 'created_by') ?? u[0])?.key }
/** Dashboard filters that a source can answer. One it can't answer is skipped, and reported so the tile can say so. */
export function dashFilter(f: DashFilters, range: Range | null, fields: FieldDef[], s: Pick<Settings, 'date_field' | 'person_field'>, source?: string): { filter: Filter; skipped: string[] } {
  const parts: Filter[] = [], skipped: string[] = []
  if (range) { const k = s.date_field ?? defaultDate(fields); if (k) parts.push({ field: k, op: 'between', value: k.endsWith('_at') ? [range.from, `${range.to}T23:59:59Z`] : [range.from, range.to] }); else skipped.push('period') }
  if (f.users?.length) { const k = s.person_field ?? defaultPerson(fields); if (k) parts.push({ field: k, op: 'in', value: f.users }); else skipped.push('person') }
  if (f.project_id) { if (source === 'projects') parts.push({ field: 'id', op: 'eq', value: f.project_id }); else if (fields.some((x) => x.key === 'project_id')) parts.push({ field: 'project_id', op: 'eq', value: f.project_id }); else skipped.push('project') }
  return { filter: both(...parts), skipped }
}

// ── results ──
export const measureKey = (r: Result) => (r.columns.some((c) => c.key === 'value') || !r.columns.length ? 'value' : r.columns.at(-1)!.key)
export const total = (r: Result | { value?: unknown } | undefined): number => (!r ? 0 : 'rows' in r ? r.rows.reduce((s, x) => s + Number(x[measureKey(r)] ?? 0), 0) : Number(r.value ?? 0))
export type LabelOf = (field: string, value: unknown, row: Record<string, unknown>) => string
/** Turns grouped rows into chart rows. A second grouping becomes one series per value, biggest first, with the tail folded into "Other". */
export function toChart(r: Result, groups: string[], label: LabelOf, maxSeries = 6): { rows: Record<string, unknown>[]; series: { key: string; label: string; color?: string }[] } {
  const v = measureKey(r), [a, b] = groups; if (!a) return { rows: [], series: [] }
  if (!b) return { rows: r.rows.map((x) => ({ label: label(a, x[a], x), value: Number(x[v] ?? 0), _raw: x[a], _color: x[`${a}_color`] })), series: [{ key: 'value', label: r.columns.find((c) => c.key === v)?.label ?? 'Value' }] }
  const sums = new Map<string, { label: string; sum: number; color?: string }>(); for (const x of r.rows) { const k = String(x[b] ?? ''), o = sums.get(k) ?? { label: label(b, x[b], x), sum: 0, color: x[`${b}_color`] as string | undefined }; o.sum += Math.abs(Number(x[v] ?? 0)); sums.set(k, o) }
  const order = [...sums].sort((p, q) => q[1].sum - p[1].sum), keep = order.length > maxSeries ? order.slice(0, maxSeries - 1) : order, kept = new Map(keep.map(([k], i) => [k, `s${i}`])); const rows = new Map<string, Record<string, unknown>>()
  for (const x of r.rows) { const k = String(x[a] ?? ''), row = rows.get(k) ?? { label: label(a, x[a], x), _raw: x[a] }, s = kept.get(String(x[b] ?? '')) ?? 'other'; row[s] = Number(row[s] ?? 0) + Number(x[v] ?? 0); rows.set(k, row) }
  return { rows: [...rows.values()], series: [...keep.map(([k, o]) => ({ key: kept.get(k)!, label: o.label, color: o.color })), ...(order.length > keep.length ? [{ key: 'other', label: 'Other', color: '#8b8d98' }] : [])] }
}
/** The records behind one mark: the widget's own filter plus the group that was clicked. */
export function drillFilter(q: Query, raw: unknown, index = 0): Filter {
  const g = q.group_by?.[index]; if (!g) return q.filter ?? {}
  if (raw === null || raw === undefined || raw === '') return both(q.filter, { field: g.field, op: 'empty' })
  if (!g.bucket) return both(q.filter, { field: g.field, op: 'eq', value: raw })
  const a = parseISO(String(raw)), end = g.bucket === 'day' ? a : g.bucket === 'week' ? addDays(a, 6) : subDays(addMonths(a, { month: 1, quarter: 3, year: 12 }[g.bucket]), 1), to = format(end, 'yyyy-MM-dd')
  return both(q.filter, { field: g.field, op: 'between', value: [format(a, 'yyyy-MM-dd'), g.field.endsWith('_at') ? `${to}T23:59:59Z` : to] })
}
export const bucketLabel = (v: unknown, b: Bucket) => { const d = parseISO(String(v)); return isNaN(d.getTime()) ? String(v ?? '') : b === 'day' ? format(d, 'd MMM') : b === 'week' ? `${format(d, 'd MMM')}` : b === 'month' ? format(d, 'MMM yy') : b === 'quarter' ? `Q${Math.floor(d.getMonth() / 3) + 1} ${format(d, 'yy')}` : format(d, 'yyyy') }
/** What stops a widget from showing anything, in words, or null when it is ready. */
export function missing(type: WidgetType, s: Settings): string | null {
  const w = WIDGETS[type], n = s.query?.group_by?.filter((g) => g.field).length ?? 0
  switch (w.shape) {
    case 'measure': if (s.metric) return w.groups![0] > 0 && !s.metric_group ? 'Choose what to group by' : null; if (!s.query?.source) return 'Choose where the data comes from'; if (s.query.measure.agg !== 'count' && !s.query.measure.field) return 'Choose the field to measure'; return n < w.groups![0] ? (n ? 'Choose a second grouping' : 'Choose what to group by') : null
    case 'records': return s.source ? null : 'Choose where the records come from'; case 'report': return s.report?.name ? null : 'Choose a report'; case 'goal': return s.goal_id ? null : 'Choose a goal'
    case 'board': return s.board_id ? null : 'Choose a board'; case 'url': return embedUrl(s.url) ? null : 'Enter an address that starts with https://'; case 'date': return s.date ? null : 'Choose a date'; default: return null
  }
}
export function embedUrl(u?: string): string | null { try { const x = new URL(u ?? ''); return x.protocol === 'https:' ? x.href : null } catch { return null } }
