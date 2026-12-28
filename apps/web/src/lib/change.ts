/** Changing values where a report shows them. The engine says what can be changed (`POST /query/changeable`) and writes it; this holds what the screen needs in between. */
import { api, type Row } from './api'
import { parseCell, parseNumber } from './boards/cells'
import type { BoardFull, Column, Names } from './boards/types'
import type { Field, Resource } from './data'
import { human, parseDuration, STATUS } from './format'

/** The record that holds a value, and the value: `of` names it when it stands behind a link. */
export type Held = { id: string; table?: string; field?: string; value: unknown; of?: string; label?: string }
export type Said = { can: boolean; why?: string | null; table?: string; field?: string; through?: boolean }
export type Changeable = { source: string; on: boolean; why?: string | null; fields: Record<string, Said>; rows: Record<string, Record<string, Held>> }
/** The report values are changed in. Left out while a report is only being made. */
export type Within = { report: string } | { dashboard: string; widget: string }
/** What the maker of a report allows. Left out: those who may change the report itself. */
export type Rule = { on: boolean; fields?: string[] }
type Put = { id: string } & Record<string, unknown>
export type Undo = { update: Put[]; was: Put[] }
export type Outcome = { dry_run: boolean; changed: { id: string; was: Record<string, unknown>; now: Record<string, unknown> }[]; unchanged: number; left: { id: string; code: string; reason: string; field?: string; now?: Record<string, unknown> }[]; undo: Undo | null }
/** One value of one record, as wanted and as seen. */
export type Want = { row: string; key: string; at: Required<Pick<Held, 'id' | 'table' | 'field'>>; value: unknown; was: unknown; text?: string }

export const MOST = 500
const slot = (w: Want) => `${w.at.table}|${w.at.id}`
/** What goes to the engine: one call for each table, one entry for each record. Lines that show the same linked record ask for it once. */
export function calls(wants: Want[], seen = true): { table: string; update: Put[]; was?: Put[] }[] {
  const tables = new Map<string, Map<string, { put: Put; was: Put }>>()
  for (const w of wants) { const t = tables.get(w.at.table) ?? new Map<string, { put: Put; was: Put }>(), one = t.get(w.at.id) ?? { put: { id: w.at.id }, was: { id: w.at.id } }; one.put[w.at.field] = w.value; one.was[w.at.field] = w.was ?? null; t.set(w.at.id, one); tables.set(w.at.table, t) }
  return [...tables].flatMap(([table, m]) => { const l = [...m.values()]; return Array.from({ length: Math.ceil(l.length / MOST) }, (_, i) => l.slice(i * MOST, (i + 1) * MOST)).map((part) => ({ table, update: part.map((x) => x.put), ...(seen && { was: part.map((x) => x.was) }) })) })
}
const board = (table: string) => (table.startsWith('board:') ? table.slice(6) : null)
export const send = (c: { table: string; update: Put[]; was?: Put[] }, within?: Within, dry_run = false) => { const b = { update: c.update, was: c.was, in: within, dry_run }, id = board(c.table); return id ? api.post<Outcome>(`/boards/${id}/items/values`, b) : api.post<Outcome>(`/r/${c.table}/values`, b) }
/** The lines a refusal speaks of. */
export const linesOf = (wants: Want[], table: string, id: string) => wants.filter((w) => slot(w) === `${table}|${id}`)

/** How a field is filled in: which editor it gets and how pasted text is read. */
export type Spec = { kind: 'text' | 'long' | 'number' | 'minutes' | 'date' | 'datetime' | 'bool' | 'choice' | 'choices' | 'person' | 'record' | 'tags' | 'column'; name: string; must?: boolean; whole?: boolean; options?: { value: string; label: string; color?: string }[]; /** The table a link leads to. */ of?: string; col?: Column; board?: BoardFull }
const OWN: Record<string, Spec['kind']> = { number: 'number', date: 'date', checkbox: 'bool', select: 'choice', multi_select: 'choices', user: 'person', long_text: 'long' }
export const ofField = (f: Field): Spec => { const base = { name: human(f.name), must: f.required }
  switch (f.type) {
    case 'long': return { ...base, kind: 'long' }; case 'int': return { ...base, kind: f.name === 'minutes' || f.name.endsWith('_minutes') ? 'minutes' : 'number', whole: true }; case 'num': case 'money': case 'pct': return { ...base, kind: 'number' }
    case 'date': return { ...base, kind: 'date' }; case 'datetime': return { ...base, kind: 'datetime' }; case 'bool': return { ...base, kind: 'bool' }; case 'tags': case 'refs': return { ...base, kind: 'tags' }
    case 'enum': return { ...base, kind: 'choice', options: (f.of as string[]).map((v) => ({ value: v, label: human(v), color: STATUS[v] })) }
    case 'ref': return f.of === 'users' ? { ...base, kind: 'person' } : { ...base, kind: 'record', of: f.of as string }
    default: return { ...base, kind: 'text' }
  } }
type Own = { key: string; name: string; type: string; required?: boolean; settings?: { options?: (string | { id: string; label: string; color?: string })[] } }
/** Looks up what a field is, for the editor and for pasted text alike. */
export async function loadSpec(table: string, field: string, resources: Resource[]): Promise<Spec> {
  const id = board(table)
  if (id) {
    const b = await api.get<BoardFull>(`/boards/${id}`); if (field === 'name') return { kind: 'text', name: 'Name', must: true }
    if (field === 'group_id') return { kind: 'choice', name: 'Group', must: true, options: b.groups.map((g) => ({ value: g.id, label: g.name, color: g.color })) }
    const raw = b.columns.find((c) => c.key === field); if (!raw) throw new Error('This column isn’t on the board any more'); const col = { ...raw, settings: raw.settings ?? {} }
    return { kind: col.type === 'number' || col.type === 'progress' ? 'number' : ['text', 'email', 'phone', 'hour'].includes(col.type) ? 'text' : col.type === 'checkbox' ? 'bool' : 'column', name: col.name, col, board: b }
  }
  if (field.startsWith('custom.')) { const d = (await api.get<{ data: Own[] }>(`/r/custom_fields?limit=200&filter=${encodeURIComponent(JSON.stringify({ field: 'resource', op: 'eq', value: table }))}`)).data.find((x) => x.key === field.slice(7)); if (!d) throw new Error('This field is gone'); return { kind: OWN[d.type] ?? 'text', name: d.name, must: d.required, options: d.settings?.options?.map((o) => (typeof o === 'string' ? { value: o, label: o } : { value: o.id, label: o.label, color: o.color })) } }
  const f = resources.find((r) => r.key === table)?.fields.find((x) => x.name === field); if (!f) throw new Error('This field is gone'); const s = ofField(f)
  // A project's own statuses stand beside the built-in ones.
  if (table === 'projects' && field === 'status') { const own = (await api.get<{ data: Row[] }>('/r/project_statuses?limit=200&sort=position,name')).data; return { ...s, options: [...(s.options ?? []), ...own.map((o) => ({ value: o.id, label: String(o.name), color: o.color as string }))] } } return s
}

export type Read = { ok: true; value: unknown; text?: string } | { ok: false }
const NO: Read = { ok: false }, low = (s: string) => s.trim().toLowerCase()
/** Pasted or typed text as a value. What isn't understood is refused, never guessed. */
export async function readText(s: Spec, text: string, names: Names): Promise<Read> {
  const t = text.trim(); if (!t || t === '–') return s.must ? NO : { ok: true, value: null, text: '' }; const opt = (x: string) => s.options?.find((o) => low(o.label) === low(x) || o.value === x.trim())
  const day = (d: Column) => { const r = parseCell(d, t, names); return r.ok ? ((r.value as { date: string }).date ?? null) : null }, dated = { type: 'date', settings: {} } as unknown as Column
  switch (s.kind) {
    case 'text': if (s.col) { const r = parseCell(s.col, t, names); return r.ok ? { ...r, text: t } : NO } return { ok: true, value: t, text: t }
    case 'long': return { ok: true, value: text, text: t }
    case 'number': { const n = parseNumber(t); return n === null || (s.whole && !Number.isInteger(n)) ? NO : { ok: true, value: n } }
    case 'minutes': { const n = parseDuration(t); return n === null ? NO : { ok: true, value: n } }
    case 'date': { const d = day(dated); return d ? { ok: true, value: d } : NO }
    case 'datetime': { const d = new Date(t); return Number.isNaN(d.getTime()) ? NO : { ok: true, value: d.toISOString() } }
    case 'bool': return ['yes', 'true', '1', 'x', 'y'].includes(low(t)) ? { ok: true, value: true, text: 'Yes' } : ['no', 'false', '0', 'n'].includes(low(t)) ? { ok: true, value: false, text: 'No' } : NO
    case 'choice': { const o = opt(t); return o ? { ok: true, value: o.value, text: o.label } : NO }
    case 'choices': { const l = t.split(/[,;]/).map(opt); return l.every((o) => !!o) ? { ok: true, value: l.map((o) => o!.value), text: l.map((o) => o!.label).join(', ') } : NO }
    case 'tags': return { ok: true, value: t.split(/[,;]/).map((x) => x.trim()).filter(Boolean), text: t }
    case 'person': { const u = [...names.users].filter(([, n]) => low(n) === low(t)); return u.length === 1 ? { ok: true, value: u[0]![0], text: u[0]![1] } : NO }
    case 'record': { const r = await find(s.of!, t), same = r.filter((x) => low(x.label) === low(t)); return same.length === 1 ? { ok: true, value: same[0]!.value, text: same[0]!.label } : NO }
    case 'column': { const r = parseCell(s.col!, t, names); return r.ok ? { ...r, text: t } : NO }
  }
}
/** Records to link to, by name. */
export async function find(of: string, q: string): Promise<{ value: string; label: string }[]> {
  if (of === 'boards' || of === 'items') return (await api.get<{ results: { id: string; title: string }[] }>(`/search?types=${of === 'boards' ? 'board' : 'item'}&q=${encodeURIComponent(q || ' ')}`)).results.map((r) => ({ value: r.id, label: r.title }))
  return (await api.get<{ data: Row[] }>(`/r/${of}?limit=50&q=${encodeURIComponent(q)}`)).data.map((r) => ({ value: r.id, label: String(r.name ?? r.title ?? r.subject ?? r.number ?? 'Untitled') }))
}
/** The same value, whichever way it is written. */
export const same = (a: unknown, b: unknown) => { const e = (v: unknown) => v === null || v === undefined || v === '' || (Array.isArray(v) && !v.length); return (e(a) && e(b)) || JSON.stringify(a) === JSON.stringify(b) || (typeof a !== typeof b && a !== null && b !== null && Number(a) === Number(b) && !e(a) && !e(b)) }
/** Lines that were changed here and no longer come back stay where they stood, marked, until they are taken out. */
export function stay<T>(before: T[], now: T[], id: (r: T) => string | undefined, touched: ReadonlySet<string>): { rows: T[]; gone: Set<string> } {
  const have = new Set(now.map(id)), rows = [...now], gone = new Set<string>(); before.forEach((r, i) => { const k = id(r); if (k && touched.has(k) && !have.has(k)) { rows.splice(Math.min(i, rows.length), 0, r); gone.add(k) } }); return { rows, gone }
}
