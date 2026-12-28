import type { TableView } from './arrange'
import type { Rule } from './change'
import { addDays, endOfMonth, endOfQuarter, endOfWeek, endOfYear, format, parseISO, startOfMonth, startOfQuarter, startOfWeek, startOfYear, subDays, subMonths, subQuarters } from 'date-fns'
import type { Filter, Row } from './api'
import type { FieldDef } from './fields'
import type { FormulaDef } from './formula-box'
import type { Line, Look } from './look'

export type Agg = 'count' | 'sum' | 'avg' | 'min' | 'max' | 'median' | 'count_distinct' | /** A formula worked out on totals. */ 'formula'
export type Bucket = 'day' | 'week' | 'month' | 'quarter' | 'year'
export type Names = Record<string, string>
/** One thing shown. Without `agg` it is the field itself, and its sum or count once something is grouped. */
export type Shown = { agg?: Agg; field?: string; label?: string; format?: string; names?: Names }
export type GroupBy = { field: string; bucket?: Bucket; label?: string; names?: Names }
export type SortBy = string | { field: string; desc?: boolean; empty?: 'first' | 'last' }
/** `measures` empty but there: nothing chosen yet, so `measure` only counts along until something is. */
export type Query = { source: string; measure: { agg?: Agg; field?: string }; measures?: Shown[]; group_by?: GroupBy[]; filter?: Filter; having?: Filter; limit?: number; sort?: SortBy | SortBy[]; subtotals?: boolean; /** Formulas kept with this report, each a field `formula.<key>`. */ formulas?: FormulaDef[]; include_subitems?: boolean }
export type Column = { key: string; label: string; format?: string; kind?: string; /** There when the question named several figures. */ agg?: Agg; field?: string }
/** `all_columns` is there when a report shows only some of them. */
export type Result = { columns: Column[]; all_columns?: Column[]; rows: Record<string, unknown>[]; /** The records themselves, one per row. */ plain?: boolean; count?: number; subtotals?: Record<string, unknown>[]; left?: { groups: number }; spread?: { count: number; lowest: number; highest: number; average: number; q1: number; middle: number; q3: number; format?: string }; field?: string; of?: string }
export type Settings = { /** Whether values can be changed in its lines, and which. Left out: only by those who may change it. */ change?: Rule; /** A saved report shown here. The widget holds nothing else of it, so changes to the report follow. */ report_id?: string; /** A picture: a file of this dashboard, or an address. `src` only comes with public links. */ file_id?: string; src?: string; alt?: string; fit?: 'contain' | 'cover'; query?: Query; metric?: string; metric_group?: string; report?: { name?: string; group_by?: string; view?: 'table' | 'chart' | 'number'; column?: string }; /** Which field each dashboard filter goes by; `false` leaves this widget out. */ reach?: Record<string, string | false>; second?: Second; third?: Second; trend?: boolean; lines?: Line[]; notes?: { at: string; text: string }[]; board_id?: string; goal_id?: string; source?: string; filter?: Filter; sort?: string; columns?: string[]; limit?: number; /** How the records behind it are laid out. */ records?: Records; format?: string; target?: number; max?: number; label?: string; date?: string; date_field?: string; person_field?: string; url?: string; content?: Record<string, unknown>; compare?: boolean; unit?: string; look?: Look }
export type Records = { columns?: string[]; sort?: string; filter?: Filter }
export type Second = { measure: Query['measure']; filter?: Filter; label?: string }
export type Widget = Row & { dashboard_id: string; type: WidgetType; title: string; settings: Settings; x: number; y: number; w: number; h: number }
export type WidgetType = 'number' | 'bar' | 'line' | 'area' | 'pie' | 'donut' | 'stacked_bar' | 'battery' | 'table' | 'progress' | 'goal' | 'workload' | 'list' | 'text' | 'embed' | 'calendar' | 'gantt' | 'activity' | 'report' | 'funnel' | 'gauge' | 'countdown' | 'hbar' | 'combo' | 'multiples' | 'treemap' | 'waterfall' | 'sankey' | 'heatmap' | 'calendar_heat' | 'scatter' | 'bullet' | 'pivot' | 'grouped_bar' | 'share_bar' | 'histogram' | 'box' | 'change' | 'radar' | 'image'
export type Shape = 'measure' | 'records' | 'report' | 'goal' | 'board' | 'board?' | 'planner' | 'text' | 'url' | 'date' | 'picture'
/** What each widget needs to be told, and how big it starts. `groups` = how many groupings it needs [min, max]. */
export const WIDGETS: Record<WidgetType, { label: string; hint: string; icon: string; kind: 'Numbers' | 'Charts' | 'Work' | 'Content'; shape: Shape; groups?: [number, number]; w: number; h: number; target?: boolean; second?: boolean }> = {
  number: { label: 'Number', hint: 'One figure, with change over the period before', icon: 'hash', kind: 'Numbers', shape: 'measure', groups: [0, 0], w: 3, h: 2 },
  progress: { label: 'Progress', hint: 'A figure against its target', icon: 'loader', kind: 'Numbers', shape: 'measure', groups: [0, 0], w: 3, h: 2, target: true },
  gauge: { label: 'Gauge', hint: 'A figure on a dial', icon: 'gauge', kind: 'Numbers', shape: 'measure', groups: [0, 0], w: 3, h: 3, target: true },
  battery: { label: 'Battery', hint: 'Share of work in each status', icon: 'battery-medium', kind: 'Numbers', shape: 'measure', groups: [1, 1], w: 4, h: 2 },
  countdown: { label: 'Countdown', hint: 'Days left until a date', icon: 'hourglass', kind: 'Numbers', shape: 'date', w: 3, h: 2 },
  bar: { label: 'Bar chart', hint: 'Compare groups', icon: 'chart-column', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 6, h: 4 },
  stacked_bar: { label: 'Stacked bars', hint: 'Compare groups and what they are made of', icon: 'chart-column-stacked', kind: 'Charts', shape: 'measure', groups: [2, 2], w: 6, h: 4 },
  grouped_bar: { label: 'Bars side by side', hint: 'Compare the parts of each group with each other', icon: 'chart-no-axes-column', kind: 'Charts', shape: 'measure', groups: [2, 2], w: 6, h: 4 },
  share_bar: { label: 'Stacked to 100%', hint: 'What each group is made of, as shares', icon: 'chart-column-stacked', kind: 'Charts', shape: 'measure', groups: [2, 2], w: 6, h: 4 },
  line: { label: 'Line chart', hint: 'A trend, or several side by side', icon: 'chart-line', kind: 'Charts', shape: 'measure', groups: [1, 2], w: 6, h: 4 },
  area: { label: 'Area chart', hint: 'A trend as volume', icon: 'chart-area', kind: 'Charts', shape: 'measure', groups: [1, 2], w: 6, h: 4 },
  pie: { label: 'Pie chart', hint: 'Parts of a whole', icon: 'chart-pie', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 4, h: 4 },
  donut: { label: 'Donut chart', hint: 'Parts of a whole', icon: 'circle-dashed', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 4, h: 4 },
  funnel: { label: 'Funnel', hint: 'How much is left at each step', icon: 'filter', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 5, h: 4 },
  hbar: { label: 'Ranking', hint: 'From most to least, with names in full', icon: 'chart-bar', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 6, h: 4 },
  combo: { label: 'Bars with a line', hint: 'A second figure over the first, in the same unit', icon: 'chart-bar-big', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 6, h: 4, second: true },
  multiples: { label: 'Small charts', hint: 'One small chart per group, on the same scale', icon: 'layout-grid', kind: 'Charts', shape: 'measure', groups: [2, 2], w: 8, h: 5 },
  treemap: { label: 'Treemap', hint: 'Parts of a whole when there are many', icon: 'square-stack', kind: 'Charts', shape: 'measure', groups: [1, 2], w: 6, h: 4 },
  waterfall: { label: 'Waterfall', hint: 'How parts add up to a total', icon: 'chart-gantt', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 6, h: 4 },
  sankey: { label: 'Flow', hint: 'What goes from one group to another', icon: 'git-merge', kind: 'Charts', shape: 'measure', groups: [2, 2], w: 7, h: 5 },
  heatmap: { label: 'Heat map', hint: 'Two groups as a grid: the darker, the more', icon: 'grid-3x3', kind: 'Charts', shape: 'measure', groups: [2, 2], w: 7, h: 4 },
  calendar_heat: { label: 'Calendar heat', hint: 'One square per day', icon: 'calendar-days', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 9, h: 3 },
  radar: { label: 'Radar', hint: 'Compare the shape of groups around a circle', icon: 'radar', kind: 'Charts', shape: 'measure', groups: [1, 2], w: 6, h: 5 },
  scatter: { label: 'Scatter chart', hint: 'Two figures per group, and size as a third', icon: 'chart-scatter', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 6, h: 4, second: true },
  histogram: { label: 'Histogram', hint: 'How often each size of a number occurs', icon: 'chart-column-increasing', kind: 'Charts', shape: 'measure', groups: [0, 0], w: 6, h: 4 },
  box: { label: 'Box plot', hint: 'Per group the usual range of a number and what lies far outside', icon: 'chart-candlestick', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 6, h: 4 },
  change: { label: 'Change', hint: 'Each group against the period before, largest change first', icon: 'arrow-up-down', kind: 'Charts', shape: 'measure', groups: [1, 1], w: 6, h: 4 },
  bullet: { label: 'Target bars', hint: 'A bar per group with a mark at the target', icon: 'target', kind: 'Numbers', shape: 'measure', groups: [1, 1], w: 6, h: 3, target: true },
  pivot: { label: 'Pivot table', hint: 'Rows by columns, with subtotals', icon: 'table-properties', kind: 'Charts', shape: 'measure', groups: [2, 3], w: 8, h: 5 },
  table: { label: 'Summary table', hint: 'The records themselves, or totals by up to three groups', icon: 'table-2', kind: 'Charts', shape: 'measure', groups: [0, 3], w: 6, h: 4 },
  report: { label: 'Business report', hint: 'Utilisation, profitability, cash flow and more', icon: 'chart-no-axes-combined', kind: 'Charts', shape: 'report', w: 8, h: 5 },
  list: { label: 'Records', hint: 'Rows from a board or any record type', icon: 'list', kind: 'Work', shape: 'records', w: 6, h: 4 },
  calendar: { label: 'Calendar', hint: 'Dated records in a month', icon: 'calendar', kind: 'Work', shape: 'records', w: 6, h: 5 },
  gantt: { label: 'Timeline', hint: "A board's schedule and critical path", icon: 'chart-gantt', kind: 'Work', shape: 'board', w: 8, h: 5 },
  workload: { label: 'Workload', hint: 'Who has room and who has too much', icon: 'users', kind: 'Work', shape: 'planner', w: 6, h: 4 },
  goal: { label: 'Goal', hint: 'A goal and its key results', icon: 'target', kind: 'Work', shape: 'goal', w: 4, h: 3 },
  activity: { label: 'Activity', hint: 'What changed, as it happens', icon: 'activity', kind: 'Work', shape: 'board?', w: 4, h: 4 },
  text: { label: 'Text', hint: 'Notes, headings and links', icon: 'type', kind: 'Content', shape: 'text', w: 4, h: 3 },
  image: { label: 'Picture', hint: 'A logo, a photo or a drawing', icon: 'image', kind: 'Content', shape: 'picture', w: 4, h: 4 },
  embed: { label: 'Web page', hint: 'Another page, shown inside this one', icon: 'app-window', kind: 'Content', shape: 'url', w: 6, h: 5 },
}

// ── dashboard-wide filters ──
export type DashFilters = { period?: string; from?: string; to?: string; users?: string[]; project_id?: string; /** Choices for the filters a dashboard has of its own, by key. */ more?: Record<string, string[]>; /** What was clicked in a chart to narrow the others. */ cross?: Cross[]; /** What was done with tables: by widget, or `report`. */ tables?: Record<string, TableView> }
export type Cross = { key: string; source: string; field: string; bucket?: string; value: unknown; label: string; /** Widget it was clicked in. */ from?: string }
/** A filter of a dashboard. Without a list of its own it has the usual three. */
export type Control = { key: string; kind: 'period' | 'person' | 'record' | 'choice'; label: string; of?: string; field?: string; source?: string; /** Also finds its field behind the links of a table: the client of the project of an hour. */ links?: boolean; /** What it is for, shown beside it. */ about?: string; /** Readers see its value but can't change it. The engine holds it everywhere. */ locked?: boolean }
export const USUAL: Control[] = [{ key: 'period', kind: 'period', label: 'Period' }, { key: 'people', kind: 'person', label: 'People' }, { key: 'project', kind: 'record', of: 'projects', label: 'Project' }]
export const chosenFor = (f: DashFilters, c: Control): string[] => (c.key === 'people' ? f.users ?? [] : c.key === 'project' ? (f.project_id ? [f.project_id] : f.more?.project ?? []) : f.more?.[c.key] ?? [])
export function choose(f: DashFilters, c: Control, v: string[]): DashFilters { const more = { ...f.more }; if (c.key === 'people') return { ...f, users: v.length ? v : undefined }; delete more[c.key]; if (c.key === 'project' && v.length < 2) return { ...f, project_id: v[0], more }; if (c.key === 'project') return { ...f, project_id: undefined, more: { ...more, project: v } }; return { ...f, more: v.length ? { ...more, [c.key]: v } : more } }
/** Whether anything is chosen, leaving empty lists aside. */
export const isSet = (f: DashFilters) => !!(f.period || f.users?.length || f.project_id || f.cross?.length || Object.values(f.more ?? {}).some((v) => v.length))
/** Locked filters keep the value the dashboard was given, whatever an address or a kept choice says. */
export const held = (f: DashFilters, controls: Control[], own: DashFilters): DashFilters => controls.filter((c) => c.locked).reduce((o, c) => (c.kind === 'period' ? { ...o, period: own.period, from: own.from, to: own.to } : choose(o, c, chosenFor(own, c))), f)
/** What the reader chose, without what is locked. */
export const free = (f: DashFilters, controls: Control[]) => held(f, controls, {})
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
const DATE_FIRST = ['date', 'issue_date', 'starts_at', 'start_date', 'due_date', 'expected_close', 'due', 'timeline']
const dates = (fields: FieldDef[]) => fields.filter((f) => f.kind === 'date')
/** Best date for a source: its own business date if it has one, otherwise when the record was made. */
export const defaultDate = (fields: FieldDef[]) => DATE_FIRST.map((k) => dates(fields).find((f) => f.key === k)).find(Boolean)?.key ?? dates(fields).find((f) => !['created_at', 'updated_at', 'created_by'].includes(f.key))?.key ?? (fields.some((f) => f.key === 'created_at') ? 'created_at' : undefined)
export const defaultPerson = (fields: FieldDef[]) => { const u = fields.filter((f) => f.kind === 'user'); return (['assignee', 'user_id', 'owner_id', 'manager_id'].map((k) => u.find((f) => f.key === k)).find(Boolean) ?? u.find((f) => f.key !== 'created_by') ?? u[0])?.key }
// ── results ──
/** The figures of a question that asks for several: `value`, `value_2` and on. */
export const asked = (r: Result) => (r.all_columns ?? r.columns).filter((c) => c.agg)
export const measureKey = (r: Result) => { const c = r.all_columns ?? r.columns; return c.some((x) => x.key === 'value') || !c.length ? 'value' : c.at(-1)!.key }
export const total = (r: Result | { value?: unknown } | undefined): number => (!r ? 0 : 'rows' in r ? r.rows.reduce((s, x) => s + Number(x[measureKey(r)] ?? 0), 0) : Number(r.value ?? 0))
export type LabelOf = (field: string, value: unknown, row: Record<string, unknown>) => string
/** Turns grouped rows into chart rows. A second grouping becomes one series per value, biggest first, with the tail folded into "Other". */
export function toChart(r: Result, groups: string[], label: LabelOf, maxSeries = 6): { rows: Record<string, unknown>[]; series: { key: string; label: string; color?: string; raw?: unknown }[] } {
  const v = measureKey(r), [a, b] = groups; if (!a) return { rows: [], series: [] }
  const all = asked(r), other = (x: Record<string, unknown>) => (x._other ? { _other: x._other } : {}); if (all.length > 1) return { rows: r.rows.map((x) => ({ label: label(a, x[a], x), _raw: x[a] ?? null, ...other(x), ...Object.fromEntries(all.map((c) => [c.key, Number(x[c.key] ?? 0)])) })), series: all.map((c) => ({ key: c.key, label: r.columns.find((x) => x.key === c.key)?.label ?? c.label, raw: c.key })) }
  if (!b) return { rows: r.rows.map((x) => ({ label: label(a, x[a], x), value: Number(x[v] ?? 0), _raw: x[a] ?? null, _color: x[`${a}_color`], ...(x._other ? { _other: x._other } : {}) })), series: [{ key: 'value', label: r.columns.find((c) => c.key === v)?.label ?? 'Value' }] }
  const sums = new Map<string, { label: string; sum: number; raw?: unknown; color?: string }>(); for (const x of r.rows) { const k = String(x[b] ?? ''), o = sums.get(k) ?? { label: label(b, x[b], x), sum: 0, raw: x[b] ?? null, color: x[`${b}_color`] as string | undefined }; o.sum += Math.abs(Number(x[v] ?? 0)); sums.set(k, o) }
  const order = [...sums].sort((p, q) => q[1].sum - p[1].sum), keep = order.length > maxSeries ? order.slice(0, maxSeries - 1) : order, kept = new Map(keep.map(([k], i) => [k, `s${i}`])); const rows = new Map<string, Record<string, unknown>>()
  for (const x of r.rows) { const k = x._other ? '_other' : String(x[a] ?? ''), row = rows.get(k) ?? { label: label(a, x[a], x), _raw: x[a] ?? null, ...(x._other ? { _other: x._other } : {}) }, s = kept.get(String(x[b] ?? '')) ?? 'other'; row[s] = Number(row[s] ?? 0) + Number(x[v] ?? 0); rows.set(k, row) }
  return { rows: [...rows.values()], series: [...keep.map(([k, o]) => ({ key: kept.get(k)!, label: o.label, color: o.color, raw: o.raw })), ...(order.length > keep.length ? [{ key: 'other', label: 'Other', color: '#8b8d98' }] : [])] }
}
/** A stretch of time with nothing in it still belongs on the axis: adds the missing days, weeks or months between the first and the last. */
export function fillTime<T extends { _raw?: unknown }>(rows: T[], b: Bucket, zero: Record<string, number>): (T | Record<string, unknown>)[] {
  const keys = rows.map((r) => r._raw).filter((k): k is string => typeof k === 'string').sort(); if (keys.length < 2) return rows
  const day = (k: string) => { const q = /^(\d{4})-Q(\d)$/.exec(k); return q ? new Date(+q[1]!, (+q[2]! - 1) * 3, 1) : /^\d{4}$/.test(k) ? new Date(+k, 0, 1) : parseISO(k.length === 7 ? `${k}-01` : k) }, key = (d: Date) => (b === 'month' ? format(d, 'yyyy-MM') : b === 'quarter' ? `${format(d, 'yyyy')}-Q${format(d, 'Q')}` : b === 'year' ? format(d, 'yyyy') : format(d, 'yyyy-MM-dd'))
  const by = new Map(rows.map((r) => [r._raw, r])), out: (T | Record<string, unknown>)[] = rows.filter((r) => typeof r._raw !== 'string'), end = day(keys.at(-1)!); for (let d = day(keys[0]!), n = 0; d <= end && n < 5000; n++) { const k = key(d); out.push(by.get(k) ?? { label: bucketLabel(k, b), _raw: k, ...zero }); d = b === 'day' ? addDays(d, 1) : b === 'week' ? addDays(d, 7) : new Date(d.getFullYear(), d.getMonth() + { month: 1, quarter: 3, year: 12 }[b], 1) }
  // Beyond a year a day alone says too little.
  if ((b === 'day' || b === 'week') && end.getTime() - day(keys[0]!).getTime() > 366 * 864e5) return out.map((r) => (typeof r._raw === 'string' ? { ...r, label: format(day(r._raw), 'd MMM yy') } : r))
  return out
}
export const bucketLabel = (v: unknown, b: Bucket) => { const s = /^(\d{4})-Q(\d)$/.exec(String(v)); if (s) return `Q${s[2]} ${s[1]!.slice(2)}`; const d = parseISO(String(v)); return isNaN(d.getTime()) ? String(v ?? '') : b === 'day' ? format(d, 'd MMM') : b === 'week' ? `${format(d, 'd MMM')}` : b === 'month' ? format(d, 'MMM yy') : b === 'quarter' ? `Q${Math.floor(d.getMonth() / 3) + 1} ${format(d, 'yy')}` : format(d, 'yyyy') }
const many = (q: Query) => (q.measures?.length ?? 0) > 1
/** Charts where several figures stand in for the second grouping. */
export const TOGETHER: WidgetType[] = ['stacked_bar', 'grouped_bar', 'share_bar', 'multiples']
/** What stops a widget from showing anything, in words, or null when it is ready. */
export function missing(type: WidgetType, s: Settings): string | null {
  if (s.report_id) return null
  const w = WIDGETS[type], n = s.query?.group_by?.filter((g) => g.field).length ?? 0
  switch (w.shape) {
    case 'measure': if (s.metric) return w.groups![0] > 0 && !s.metric_group ? 'Choose what to group by' : null; if (!s.query?.source) return 'Choose where the data comes from'; if (s.query.measures && !s.query.measures.length && !n) return 'Choose what to show'; if (s.query.measure.agg && s.query.measure.agg !== 'count' && !s.query.measure.field) return 'Choose the field to measure'; if ((type === 'histogram' || type === 'box') && !s.query.measure.field) return 'Choose the number to look at'; if (n < w.groups![0] && !(n === w.groups![0] - 1 && n > 0 && many(s.query) && TOGETHER.includes(type))) return n ? 'Choose a second grouping' : 'Choose what to group by'; return w.second && !s.second?.measure?.agg && !many(s.query) ? 'Choose the second figure' : null
    case 'records': return s.source ? null : 'Choose where the records come from'; case 'report': return s.report?.name ? null : 'Choose a report'; case 'goal': return s.goal_id ? null : 'Choose a goal'
    case 'board': return s.board_id ? null : 'Choose a board'; case 'url': return embedUrl(s.url) ? null : 'Enter an address that starts with https://'; case 'date': return s.date ? null : 'Choose a date'; case 'picture': return s.file_id || s.src || embedUrl(s.url) ? null : 'Choose a picture'; default: return null
  }
}
export function embedUrl(u?: string): string | null { try { const x = new URL(u ?? ''); return x.protocol === 'https:' ? x.href : null } catch { return null } }
/** What a page inside a widget may do. A page from this very address gets no origin of its own, or it could reach out of its frame. None may move the page around it. */
export const sandbox = (u: string, here = typeof location === 'undefined' ? '' : location.host) => `allow-scripts allow-forms allow-popups${new URL(u).host === here ? '' : ' allow-same-origin'}`
