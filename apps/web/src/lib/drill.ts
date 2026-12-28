/** What is behind a figure: the question or report it came from, and the groups opened so far. All of it fits in an address, so every level can be shared. */
import type { Filter, Row } from './api'
import { date, human } from './format'
import type { FieldDef, FieldKind } from './fields'
import type { Query, Records } from './widgets'

export type Step = { field: string; bucket?: string; value: unknown }
/** As the engine hands it out with every figure. */
export type Ask = { query: Query & { path?: Step[] } } | { report: string; from?: string | null; to?: string | null; group_by?: string | null; project_id?: string | null; company_id?: string | null; user_id?: string | null; column?: string }
export type Drill = { ask: Ask; title: string; path: Step[]; /** Which figure was clicked, when the question has several. */ measure?: string; by?: string; cols?: string[]; /** How the report lays them out, wherever nothing else is chosen. */ records?: Records; sort?: string; q?: string; filter?: Filter; page?: number; /** The widget it was clicked in, where a filter is locked: the engine then asks what that widget asks. */ on?: { dashboard: string; widget: string; filters: object } }
export type Figure = { value: unknown; value_label: string; format?: string; adds_up: boolean; trail: { field: string; label: string; value: unknown; value_label: string }[]; fields: { key: string; label: string; kind: string; of?: string; format?: string; group: boolean; options?: { value: string; label: string; color?: string }[] }[]; groups?: { key: string; label: string }[]; count: number; rows: (Record<string, unknown> & { _record?: { type: string; id: string } | null })[]; columns: { key: string; label: string; kind?: string; of?: string; format?: string; sum?: boolean; /** The field an amount comes from. */ field?: string }[]; own?: boolean }

export const SIZE = 50
/** Drops what is empty, so addresses stay short. */
const lean = (o: unknown): unknown => (Array.isArray(o) ? o.map(lean) : o && typeof o === 'object' ? Object.fromEntries(Object.entries(o).filter(([k, v]) => k === 'value' || (v !== null && v !== undefined && v !== '' && !(Array.isArray(v) && !v.length) && !(typeof v === 'object' && !Array.isArray(v) && !Object.keys(v as object).length))).map(([k, v]) => [k, lean(v)])) : o)
export const drillUrl = (d: Drill) => `/reports/drill?d=${encodeURIComponent(JSON.stringify(lean(d)))}`
export function readDrill(s: string | null): Drill | null {
  try { const d = JSON.parse(s ?? '') as Drill; return d && typeof d.ask === 'object' && d.ask && ('query' in d.ask ? typeof d.ask.query?.source === 'string' : typeof d.ask.report === 'string') ? { ...d, title: String(d.title ?? ''), path: Array.isArray(d.path) ? d.path : [] } : null } catch { return null }
}
/** The call that answers it. `by` is a field, with `:month` and the like for dates. */
export function drillCall(d: Drill, csv = false): [path: string, body: Record<string, unknown>] {
  const [field, bucket] = (d.by ?? '').split(':'), rest = { on: d.on, path: d.path, q: d.q, filter: d.filter, sort: d.sort, ...(d.by ? { group_by: { field, bucket } } : { columns: d.cols, limit: csv ? undefined : SIZE, offset: csv ? undefined : (d.page ?? 0) * SIZE }), ...(csv && { format: 'csv' }) }
  if ('query' in d.ask) return ['/query/drill', { query: d.ask.query, measure: d.measure, records: d.records, ...rest }]
  const { report, column, ...asked } = d.ask; return [`/reports/${encodeURIComponent(report)}/drill`, { report: Object.fromEntries(Object.entries(asked).filter(([, v]) => v)), column, records: d.records, ...rest }]
}
/** Opens one group and shows what is in it: the next level, or the records when there is nothing left to group by. */
export const deeper = (d: Drill, value: unknown): Drill => { const [field, bucket] = d.by!.split(':'); return { ask: d.ask, on: d.on, title: d.title, path: [...d.path, { field: field!, ...(bucket && { bucket }), value }], measure: d.measure, records: d.records, filter: d.filter, q: d.q, cols: d.cols } }
const KIND: Record<string, FieldKind> = { person: 'user', record: 'ref', yes_no: 'bool' }
export const fieldDef = (f: Figure['fields'][number]): FieldDef => ({ key: f.key, label: f.label, kind: KIND[f.kind] ?? (f.kind as FieldKind), of: f.of, format: f.format, options: f.options })
/** Everything a level can be split by. Dates come by month, quarter, week and day. */
export function ways(fig: Pick<Figure, 'fields' | 'groups' | 'trail'>): { value: string; label: string }[] {
  if (fig.groups) return fig.groups.map((g) => ({ value: g.key, label: g.label }))
  const open = new Set(fig.trail.map((t) => t.field)); return fig.fields.filter((f) => f.group && f.key !== 'id').flatMap((f) => (f.kind === 'date' ? [['month', 'month'], ['quarter', 'quarter'], ['week', 'week'], ['day', 'day']].map(([b, l]) => ({ value: `${f.key}:${b}`, label: `${f.label}, by ${l}` })) : open.has(f.key) ? [] : [{ value: f.key, label: f.label }]))
}
/** Months, quarters and days come as text that sorts; people read them as dates. */
export const said = (s: string): string => (/^\d{4}-\d\d$/.test(s) ? date(`${s}-01`, 'MMM yyyy') : /^\d{4}-Q\d$/.test(s) ? `${s.slice(5)} ${s.slice(0, 4)}` : /^\d{4}-\d\d-\d\d(T\d\d:\d\d[\d:.]*(Z|[+-]\d\d:?\d\d))?$/.test(s) ? date(s) : /^[a-z]+(_[a-z]+)+$/.test(s) ? human(s) : s)
/** Rows from the engine in the shape the widgets draw. */
export const asRows = (rows: Figure['rows'] = []): Row[] => rows.map((r, i) => ({ ...r, id: r._record?.id ?? String(i), _labels: Object.fromEntries(Object.entries(r).filter(([k, v]) => k.endsWith('_label') && v !== null).map(([k, v]) => [k.slice(0, -6), String(v)])) }))
