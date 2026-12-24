import type { Resource } from './data'
import type { BoardDef } from './fields'
import type { Level, Reason } from './duplicates'
import { human } from './format'
export type Source = { key: string; label: string; description?: string; kind: 'file' | 'api'; accept?: string; help?: string; /** Can hand over attachments too. */ files?: boolean; fields?: { name: string; label: string; type: 'text' | 'password'; required?: boolean; help?: string }[] }
export type Column = { name: string; sample?: (string | null)[]; suggested_type?: string; suggested_target: string }
export type Table = { name: string; rows: number; files?: number; suggested_target: string; columns: Column[] }
export type Issue = { table?: string; row?: number | null; column?: string | null; message: string; severity?: 'error' | 'warning' }
export type Job = { mapping?: { tables?: Record<string, { target?: string }> }; id: string; job_id?: string; source: string; name?: string | null; kind?: string; status: 'analyzing' | 'draft' | 'running' | 'done' | 'failed' | 'rolled_back'; tables: Table[]; people?: { value: string; user_id: string | null; name?: string | null }[]; stats?: { total?: number; processed?: number; created?: number; updated?: number; skipped?: number; failed?: number; warnings?: number; files?: number; files_total?: number; error?: string } | null; errors?: Issue[] | null; created_at?: string; finished_at?: string | null }
export type ColMap = { target: string; type?: string }
export type TableMap = { on: boolean; target: string; board_id?: string | null; board_name: string; workspace_id?: string | null; month_first?: boolean; existing?: Existing; unsure?: 'create' | 'skip'; decisions?: Record<string, string>; columns: Record<string, ColMap> }
/** What happens to a row whose record is already here. */
export type Existing = 'update' | 'skip' | 'create' | 'ask'
export type Candidate = { id: string | null; row: number | null; title: string; url: string | null; level: Level; reasons: Reason[] }
export type PreviewRow = { row: number; title: string; candidates: Candidate[] }
export type TablePreview = { name: string; target: string; existing: Existing; rows: number; new: number; matched: number; unsure: number; in_file: number; skipped: number; matched_rows: PreviewRow[]; unsure_rows: PreviewRow[] }
export type Plan = { tables: Record<string, TableMap>; people: Record<string, string | null> }
export type Opt = { value: string; label: string; hint?: string }

const col = (c: Column): ColMap => ({ target: c.suggested_target, ...(c.suggested_target === 'new' ? { type: c.suggested_type } : {}) })
export const start = (j: Job): Plan => ({ tables: Object.fromEntries(j.tables.map((t) => [t.name, { on: t.suggested_target !== 'skip', target: t.suggested_target === 'skip' ? 'board' : t.suggested_target, board_name: t.name, columns: Object.fromEntries(t.columns.map((c) => [c.name, col(c)])) }])), people: Object.fromEntries((j.people ?? []).map((p) => [p.value, p.user_id])) })
/** Only one column can be the name, the group and so on; "new", "skip", "description" and "comment" can repeat. */
const REPEAT = new Set(['new', 'skip', 'description', 'comment'])
export function setColumn(t: TableMap, name: string, to: ColMap): TableMap {
  const columns = { ...t.columns, [name]: to }; if (!REPEAT.has(to.target)) for (const [k, v] of Object.entries(columns)) if (k !== name && v.target === to.target) columns[k] = { target: 'skip' }
  return { ...t, columns }
}
export function boardTargets(def?: BoardDef): Opt[] { return [{ value: 'name', label: 'Item name' }, { value: 'group', label: 'Group' }, { value: 'parent', label: 'Parent item', hint: 'Makes it a subitem' }, { value: 'id', label: 'Id in the other system', hint: 'Importing again updates instead of duplicating' }, { value: 'description', label: 'Description' }, { value: 'comment', label: 'Comment' }, { value: 'new', label: 'New column' }, ...(def?.columns ?? []).filter((c) => c.scope !== 'subitem').map((c) => ({ value: c.key, label: c.name, hint: 'Existing column' })), { value: 'skip', label: "Don't import" }] }
export function recordTargets(r?: Resource): Opt[] { return [...(r?.fields ?? []).filter((f) => !f.readonly && f.type !== 'json').map((f) => ({ value: f.name, label: human(f.name), hint: f.required ? 'Required' : undefined })), { value: 'id', label: 'Id in the other system', hint: 'Importing again updates instead of duplicating' }, { value: 'new', label: 'New custom field' }, { value: 'skip', label: "Don't import" }] }
export function tableProblem(name: string, t: TableMap, r?: Resource): string | null {
  if (!t.on) return null; const used = new Set(Object.values(t.columns).map((c) => c.target))
  if (t.target === 'board' && t.board_id === '') return `${name}: choose a board`
  if (t.target === 'board') return !used.has('name') ? `${name}: choose which column holds the item name` : !t.board_id && !t.board_name.trim() ? `${name}: name the new board` : null
  const miss = r?.fields.find((f) => f.required && !f.readonly && !used.has(f.name)); return miss ? `${name}: nothing fills “${human(miss.name)}”, which every ${human(r!.singular).toLowerCase()} needs` : null
}
export function toMapping(p: Plan) {
  return { people: p.people, tables: Object.fromEntries(Object.entries(p.tables).filter(([, t]) => t.on).map(([n, t]) => [n, { target: t.target, ...(t.target === 'board' ? (t.board_id ? { board_id: t.board_id } : { board_name: t.board_name.trim(), ...(t.workspace_id ? { workspace_id: t.workspace_id } : {}) }) : {}), ...(t.month_first === undefined ? {} : { month_first: t.month_first }), ...(t.target === 'board' ? {} : { existing: t.existing, unsure: t.existing === 'ask' ? undefined : t.unsure, decisions: Object.keys(t.decisions ?? {}).length ? t.decisions : undefined }), columns: t.columns }])) }
}
/** Dates like 03/04/2025 read differently by country, so ask when a table has any. */
export const ambiguousDates = (t: Table) => t.columns.some((c) => (c.sample ?? []).some((s) => { const m = /^\s*(\d{1,2})[/.-](\d{1,2})[/.-]\d{2,4}\b/.exec(s ?? ''); return !!m && +m[1]! <= 12 && +m[2]! <= 12 && m[1] !== m[2] }))
export const progress = (j: Job) => { const s = j.stats; return s?.total ? Math.min(100, ((s.processed ?? 0) / s.total) * 100) : 0 }
/** How a candidate is written down as a decision. */
export const decision = (c: Candidate) => c.id ?? `row:${c.row}`
/** The counts once the decisions so far are applied, so they follow every click without asking the engine again. */
export function tally(p: TablePreview, decisions: Record<string, string> = {}, unsure: 'create' | 'skip' = 'create') {
  const n = { new: p.new, matched: p.matched, in_file: p.in_file, unsure: p.unsure, skipped: p.skipped }, ask = p.existing === 'ask'
  const known = new Set(p.unsure_rows.map((r) => String(r.row)))
  for (const [row, d] of Object.entries(decisions)) { if (!known.has(row)) continue; n.unsure--; if (d === 'create') n.new++; else if (d === 'skip') n.skipped++; else if (d.startsWith('row:')) n.in_file++; else n.matched++ }
  return { ...n, /** Rows that will become new records, undecided ones included. */ adds: n.new + (ask || unsure === 'skip' ? 0 : n.unsure), out: n.skipped + (ask || unsure === 'skip' ? n.unsure : 0) }
}
