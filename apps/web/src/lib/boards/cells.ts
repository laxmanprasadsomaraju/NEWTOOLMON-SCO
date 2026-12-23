/** What each column type stores, how it reads as text, and how text turns back into a value. */
import { hm, HUES, num } from '@/lib/format'
import { fmtDay, isoWeek, parseDate, parseTime, startOfWeek, addDays, today, type DateRange } from './dates'
import type { Column, ColumnType, DepRef, Item, Names, Option, PersonRef } from './types'

export const COMPUTED = new Set<ColumnType>(['formula', 'mirror', 'rollup', 'auto_number', 'item_id', 'created_log', 'updated_log', 'time_tracking', 'file'])
/** Types whose stored value the user types or picks. Buttons act; files and timers have their own endpoints. */
export const isEditable = (c: Column) => !COMPUTED.has(c.type) && c.type !== 'button'
const NUMERIC = new Set<ColumnType>(['number', 'rating', 'progress', 'formula', 'mirror', 'rollup', 'time_tracking', 'auto_number'])
export const isNumeric = (c: Column) => NUMERIC.has(c.type)
export const GROUPABLE = new Set<ColumnType>(['status', 'dropdown', 'tags', 'people', 'checkbox', 'country', 'rating', 'date', 'relation', 'record', 'text', 'timezone', 'color', 'week'])
export const isMultiGroup = (c: Column) => c.type === 'tags' || c.type === 'people' || c.type === 'relation' || c.type === 'record' || (c.type === 'dropdown' && !!c.settings.multiple)

export function valueOf(item: Pick<Item, 'cells' | 'computed'>, c: Column | undefined): unknown { if (!c) return undefined; const v = item.cells[c.key]; return v === undefined || v === null ? item.computed?.[c.key] : v }
export const isEmpty = (v: unknown) => v === null || v === undefined || v === '' || (Array.isArray(v) && !v.length)
export const options = (c: Column): Option[] => c.settings.options ?? []
export const optionOf = (c: Column, id: unknown) => options(c).find((o) => o.id === id)
export const asList = (v: unknown): string[] => (Array.isArray(v) ? v.map((x) => (typeof x === 'object' && x ? String((x as { id: string }).id) : String(x))) : v ? [String(v)] : [])
export const asPeople = (v: unknown): PersonRef[] => (Array.isArray(v) ? v.map((x) => (typeof x === 'string' ? { id: x, kind: 'user' as const } : (x as PersonRef))) : [])
export const asDeps = (v: unknown): DepRef[] => (Array.isArray(v) ? v.map((x) => (typeof x === 'string' ? { id: x, type: 'FS' as const, lag: 0 } : { ...(x as DepRef), type: (x as DepRef).type ?? 'FS', lag: (x as DepRef).lag ?? 0 })) : [])
export type LinkValue = { text: string; href: string }
export function asLink(type: ColumnType, v: unknown): LinkValue | null {
  if (!v) return null
  const o = typeof v === 'string' ? { text: v } as Record<string, string> : (v as Record<string, string>), raw = o.url ?? o.email ?? o.phone ?? o.text ?? ''
  if (!raw) return null
  const href = type === 'email' ? `mailto:${raw}` : type === 'phone' ? `tel:${raw.replace(/[^\d+*#]/g, '')}` : safeUrl(raw)
  return { text: o.text || raw, href }
}
/** Only web, mail and phone links are ever rendered as links; `javascript:` and friends become inert. */
export function safeUrl(raw: string) { const s = raw.trim(); if (/^(https?:|mailto:|tel:)/i.test(s) || (s.startsWith('/') && !/^\/[/\\]/.test(s))) return s; return /^[a-z][a-z0-9+.-]*:(?!\d)/i.test(s) ? '' : /^[^\s/\\]+\.[^\s]+$/.test(s) ? `https://${s}` : '' }
/** The date span an item covers according to a date, timeline or week column (with an optional separate end column). */
export function spanOf(item: Item, start?: Column, end?: Column): DateRange | null {
  const read = (c?: Column): DateRange | null => { const v = c && (valueOf(item, c) as { date?: string; start?: string; end?: string } | string | null); if (!v) return null; if (typeof v === 'string') return /^\d{4}-\d\d-\d\d/.test(v) ? { start: v.slice(0, 10), end: v.slice(0, 10) } : null; if (v.date) return { start: v.date, end: v.date }; return v.start ? { start: v.start, end: v.end ?? v.start } : null }
  const a = read(start), b = end && end !== start ? read(end) : null
  if (!a) return b
  return b ? (b.end >= a.start ? { start: a.start, end: b.end } : a) : a
}
export const isDateLike = (c: Column) => c.type === 'date' || c.type === 'timeline' || c.type === 'week'
/** Cell patch that gives an item a new span, whatever mix of date/timeline columns the view uses. */
export function spanPatch(item: Item, span: DateRange, start: Column, end?: Column): Record<string, unknown> {
  const write = (c: Column, d: DateRange, side: 'start' | 'end') => c.type === 'date' ? { ...((item.cells[c.key] as object | null) ?? {}), date: d[side] } : c.type === 'week' ? { start: startOfWeek(d.start), end: addDays(startOfWeek(d.start), 6) } : { start: d.start, end: d.end }
  return end && end !== start ? { [start.key]: write(start, span, 'start'), [end.key]: write(end, span, 'end') } : { [start.key]: write(start, span, 'start') }
}
export function fmtNumber(v: unknown, s: Column['settings']) {
  const n = Number(v); if (v === null || v === undefined || Number.isNaN(n)) return ''
  const t = s.decimals === undefined || s.decimals === null ? num(n, 6) : new Intl.NumberFormat(undefined, { minimumFractionDigits: s.decimals, maximumFractionDigits: s.decimals }).format(n)
  return s.unit ? (s.unit_position === 'after' || s.unit === '%' ? `${t}${s.unit.length > 1 ? ' ' : ''}${s.unit}` : `${s.unit}${t}`) : t
}
export const fmtDate = (iso: string) => (/^\d{4}-\d\d-\d\d/.test(iso) ? fmtDay(iso, { day: 'numeric', month: 'short', ...(iso.startsWith(today().slice(0, 4)) ? {} : { year: 'numeric' }) }) : iso)
let regions: Intl.DisplayNames | undefined
export const countryName = (code: string) => { try { return (regions ??= new Intl.DisplayNames(undefined, { type: 'region' })).of(code) ?? code } catch { return code } }
/** Withdrawn, reserved and pseudo codes the platform still has names for. */
const NOT_COUNTRIES = new Set('EU EZ UN ZZ XA XB QO AC CP DG EA IC TA CQ BU CS DD DY FX HV NH RH SU TP UK VD YD YU ZR AN NT'.split(' '))
let countryList: { code: string; name: string }[] | undefined
/** ISO 3166-1 alpha-2, from the platform's own region names rather than a list we would have to maintain. */
export function countries() {
  if (countryList) return countryList
  const out: { code: string; name: string }[] = []
  for (let i = 65; i < 91; i++) for (let j = 65; j < 91; j++) { const code = String.fromCharCode(i, j), name = countryName(code); if (name !== code && !NOT_COUNTRIES.has(code)) out.push({ code, name }) }
  return (countryList = out.sort((a, b) => a.name.localeCompare(b.name)))
}
export const flag = (code: string) => (/^[A-Z]{2}$/.test(code) ? String.fromCodePoint(...[...code].map((x) => 127397 + x.charCodeAt(0))) : '')

export function cellText(c: Column, v: unknown, n: Names): string {
  if (isEmpty(v)) return ''
  switch (c.type) {
    case 'status': return optionOf(c, v)?.label ?? ''
    case 'dropdown': return asList(v).map((id) => optionOf(c, id)?.label).filter(Boolean).join(', ')
    case 'tags': return asList(v).map((id) => n.tags.get(id)?.name ?? optionOf(c, id)?.label).filter(Boolean).join(', ')
    case 'people': return asPeople(v).map((p) => (p.kind === 'team' ? n.teams : n.users).get(p.id)).filter(Boolean).join(', ')
    case 'vote': return String(asList(v).length)
    case 'number': return fmtNumber(v, c.settings)
    case 'progress': return `${num(v, 0)}%`
    case 'rating': return `${num(v)}/${c.settings.max ?? 5}`
    case 'checkbox': return v ? 'Yes' : ''
    case 'date': { const d = v as { date: string; time?: string }; return d.date ? fmtDate(d.date) + (d.time ? ` ${d.time}` : '') : '' }
    case 'timeline': { const d = v as DateRange; return d.start ? `${fmtDate(d.start)} – ${fmtDate(d.end)}` : '' }
    case 'week': { const d = v as DateRange; return d.start ? `W${isoWeek(d.start)} · ${fmtDate(d.start)}` : '' }
    case 'email': case 'phone': case 'link': return asLink(c.type, v)?.text ?? ''
    case 'country': return countryName(String(v))
    case 'location': { const l = v as { address?: string; lat?: number; lng?: number }; return l.address || (typeof l.lat === 'number' ? `${l.lat}, ${l.lng}` : '') }
    case 'relation': case 'record': case 'dependency': return asList(v).map((id) => n.labels.get(id)).filter(Boolean).join(', ')
    case 'doc': return n.labels.get(String(v)) ?? 'Doc'
    case 'time_tracking': return hm(typeof v === 'object' ? (v as { minutes?: number }).minutes : v)
    case 'file': return Array.isArray(v) ? v.map((f) => (typeof f === 'object' && f ? (f as { name?: string }).name : null)).filter(Boolean).join(', ') || String(v.length) : String(v)
    case 'created_log': case 'updated_log': { const o = typeof v === 'object' ? (v as { at?: string; by?: string }) : { at: String(v) }; const d = o.at ? new Date(o.at) : null; return [d && !Number.isNaN(+d) ? d.toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' }) : '', o.by ? n.users.get(o.by) : ''].filter(Boolean).join(' · ') }
    case 'formula': case 'mirror': case 'rollup': return computedText(c, v, n)
    default: return String(v)
  }
}
function computedText(c: Column, v: unknown, n: Names): string {
  if (typeof v === 'number') return c.settings.format === 'percent' ? `${num(v * 100, 1)}%` : c.settings.format === 'duration' ? hm(v) : fmtNumber(v, c.settings)
  if (typeof v === 'boolean') return v ? 'Yes' : 'No'
  if (Array.isArray(v)) return v.map((x) => computedText(c, x, n)).filter(Boolean).join(', ')
  if (typeof v === 'object' && v) { const o = v as Record<string, unknown>; if (o.error) return `Error: ${String(o.error)}`; if ('item_id' in o) return typeof o.text === 'string' ? o.text : computedText(c, o.value, n); return o.start ? `${fmtDate(String(o.start))} – ${fmtDate(String(o.end))}` : o.date ? fmtDate(String(o.date)) : String(o.label ?? o.name ?? (o.id ? n.users.get(String(o.id)) ?? n.labels.get(String(o.id)) : '') ?? '') }
  const s = String(v); return /^\d{4}-\d\d-\d\d$/.test(s) ? fmtDate(s) : n.labels.get(s) ?? n.users.get(s) ?? s
}
/** Value that copies out to a spreadsheet: machine-readable dates and bare numbers, words for everything else. */
export function copyText(c: Column, v: unknown, n: Names): string {
  if (isEmpty(v)) return ''
  if (c.type === 'number' || c.type === 'progress' || c.type === 'rating') return String(v)
  if (c.type === 'date') { const d = v as { date: string; time?: string }; return d.time ? `${d.date} ${d.time}` : d.date }
  if (c.type === 'timeline' || c.type === 'week') { const d = v as DateRange; return `${d.start} – ${d.end}` }
  if (c.type === 'link' || c.type === 'email' || c.type === 'phone') return asLink(c.type, v)?.href.replace(/^(mailto|tel):/, '') ?? ''
  return cellText(c, v, n)
}

export type Parsed = { ok: true; value: unknown } | { ok: false }
const ok = (value: unknown): Parsed => ({ ok: true, value }), NO: Parsed = { ok: false }
/** Reads a decimal in either convention: "1,234.56" and "1.234,56" are the same number. */
export function parseNumber(t: string): number | null {
  let s = t.replace(/[^\d.,()-]/g, ''); if (!/\d/.test(s)) return null
  const neg = /^\(.*\)$/.test(s) || s.startsWith('-') || s.endsWith('-'); s = s.replace(/[()-]/g, '')
  const dot = s.lastIndexOf('.'), comma = s.lastIndexOf(',')
  if (dot >= 0 && comma >= 0) s = dot > comma ? s.replace(/,/g, '') : s.replace(/\./g, '').replace(',', '.')
  else if (comma >= 0) s = /^\d{1,3}(,\d{3})+$/.test(s) ? s.replace(/,/g, '') : s.replace(',', '.')
  else if ((s.match(/\./g) ?? []).length > 1) s = s.replace(/\./g, '')
  const n = Number(s); return Number.isFinite(n) ? (neg ? -n : n) : null
}
/** Text → stored value. Refuses rather than guesses: an unknown status or person leaves the cell as it was. */
export function parseCell(c: Column, text: string, n: Names): Parsed {
  const t = text.trim(); if (!isEditable(c)) return NO; if (!t) return ok(null)
  const low = t.toLowerCase(), byName = (m: Map<string, string>, s: string) => [...m].find(([, name]) => name.toLowerCase() === s)?.[0]
  const many = <T,>(f: (s: string) => T | undefined): Parsed => { const r = t.split(/[,;]/).map((s) => s.trim().toLowerCase()).filter(Boolean).map(f); return r.length && r.every((x) => x !== undefined) ? ok(r) : NO }
  const opt = (s: string) => options(c).find((o) => o.label.toLowerCase() === s)?.id
  switch (c.type) {
    case 'text': case 'long_text': return ok(text)
    case 'number': { const v = parseNumber(t); return v === null ? NO : ok(v) }
    case 'progress': { const v = parseNumber(t); return v === null ? NO : ok(Math.min(100, Math.max(0, v))) }
    case 'rating': { const v = parseNumber(t.split('/')[0]!); return v === null ? NO : ok(Math.min(c.settings.max ?? 5, Math.max(0, Math.round(v)))) }
    case 'status': { const id = opt(low); return id ? ok(id) : NO }
    case 'dropdown': { if (!c.settings.multiple) { const id = opt(low); return id ? ok(id) : NO } return many(opt) }
    case 'tags': return many((s) => [...n.tags].find(([, x]) => x.name.toLowerCase() === s)?.[0] ?? opt(s))
    case 'checkbox': return ['yes', 'true', '1', 'x', '✓', 'done', 'y'].includes(low) ? ok(true) : ['no', 'false', '0', 'n'].includes(low) ? ok(null) : NO
    case 'date': { const m = t.match(/^(.*?)[t ]+(\d{1,2}:\d{2}(?::\d{2})?(?:\s*[ap]m)?)$/i), d = parseDate(m ? m[1]! : t), time = m ? parseTime(m[2]!.replace(/^(\d+:\d+):\d+/, '$1')) : null; return d ? ok({ date: d, ...(time ? { time } : {}) }) : NO }
    case 'timeline': { const p = t.split(/\s+(?:–|—|-|to)\s+|\s*→\s*/i).map((x) => parseDate(x)); if (!p[0] || p.length > 2 || (p.length === 2 && !p[1])) return NO; const e = p[1] ?? p[0]; return ok(e < p[0] ? { start: e, end: p[0] } : { start: p[0], end: e }) }
    case 'week': { const d = parseDate(t.split(/\s*–\s*/)[0]!); if (!d) return NO; const s = startOfWeek(d); return ok({ start: s, end: addDays(s, 6) }) }
    case 'hour': { const h = parseTime(t); return h ? ok(h) : NO }
    case 'people': return many((s) => { const u = byName(n.users, s); if (u) return { id: u, kind: 'user' as const }; const g = byName(n.teams, s); return g ? { id: g, kind: 'team' as const } : undefined })
    case 'email': return /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(t) ? ok(t) : NO
    case 'phone': return /^[+\d(][\d\s().#*-]{3,}$/.test(t) ? ok(t) : NO
    case 'link': return safeUrl(t) ? ok(safeUrl(t)) : NO
    case 'country': { const x = countries().find((k) => k.code.toLowerCase() === low || k.name.toLowerCase() === low); return x ? ok(x.code) : NO }
    case 'color': return /^#?[0-9a-f]{6}$/i.test(t) ? ok(t.startsWith('#') ? low : `#${low}`) : NO
    case 'timezone': { const z = Intl.supportedValuesOf('timeZone').find((x) => x.toLowerCase() === low); return z || low === 'utc' ? ok(z ?? 'UTC') : NO }
    case 'location': return ok({ address: t })
    case 'relation': case 'record': return many((s) => byName(n.labels, s))
    default: return NO
  }
}

export type Bucket = { key: string; label: string; color: string; value: unknown }
export const NONE = '∅'
/** The group keys an item belongs to for a column. Items with several people or labels appear under each. */
export function groupKeys(c: Column, item: Item): string[] {
  const v = valueOf(item, c); if (c.type === 'checkbox') return [v ? 'true' : 'false']; if (isEmpty(v)) return [NONE]
  if (c.type === 'people') return asPeople(v).map((p) => `${p.kind}:${p.id}`)
  if (c.type === 'date' || c.type === 'week') return [spanOf(item, c)?.start ?? NONE]
  if (c.type === 'status' || c.type === 'dropdown') { const known = asList(v).filter((id) => optionOf(c, id)); return known.length ? known : [NONE] }
  return isMultiGroup(c) ? asList(v) : [String(v)]
}
/** Every group to show for a column: configured options in their order, then values found in the data, then "no value". */
export function bucketsFor(c: Column, items: Item[], n: Names, includeEmptyOptions = true): Bucket[] {
  const seen = new Set<string>(); for (const i of items) for (const k of groupKeys(c, i)) seen.add(k)
  const none: Bucket = { key: NONE, label: `No ${c.name.toLowerCase()}`, color: '#8b8d98', value: null }
  if (c.type === 'checkbox') return [{ key: 'false', label: 'Not checked', color: '#8b8d98', value: null }, { key: 'true', label: 'Checked', color: '#1f9d57', value: true }]
  if (c.type === 'status' || c.type === 'dropdown') { const multi = isMultiGroup(c); return [...[...options(c)].sort((a, b) => (a.position ?? 0) - (b.position ?? 0)).filter((o) => includeEmptyOptions || seen.has(o.id)).map((o) => ({ key: o.id, label: o.label, color: o.color, value: multi ? [o.id] : o.id })), ...(seen.has(NONE) || includeEmptyOptions ? [none] : [])] }
  const label = (k: string): { label: string; value: unknown; color?: string } => {
    if (c.type === 'people') { const [kind, id] = k.split(':') as ['user' | 'team', string]; return { label: (kind === 'team' ? n.teams : n.users).get(id) ?? 'Someone who left', value: [{ id, kind }] } }
    if (c.type === 'tags') return { label: n.tags.get(k)?.name ?? 'Removed tag', color: n.tags.get(k)?.color, value: [k] }
    if (c.type === 'relation' || c.type === 'record') return { label: n.labels.get(k) ?? 'Untitled', value: [k] }
    if (c.type === 'date') return { label: fmtDate(k), value: { date: k } }
    if (c.type === 'week') return { label: `Week of ${fmtDate(k)}`, value: { start: k, end: addDays(k, 6) } }
    if (c.type === 'country') return { label: countryName(k), value: k }
    if (c.type === 'rating') return { label: '★'.repeat(Number(k) || 0) || '0', value: Number(k) }
    if (c.type === 'color') return { label: k, value: k, color: k }
    return { label: k, value: k }
  }
  const byKey = c.type === 'date' || c.type === 'week' || c.type === 'rating', found = [...seen].filter((k) => k !== NONE).map((k) => ({ key: k, ...label(k) }))
  found.sort((a, b) => (byKey ? a.key.localeCompare(b.key, undefined, { numeric: true }) : a.label.localeCompare(b.label)))
  return [...found.map((f, i) => ({ ...f, color: f.color ?? HUES[i % (HUES.length - 1)]! })), ...(seen.has(NONE) ? [none] : [])]
}
const idOf = (x: unknown) => (typeof x === 'object' && x ? String((x as { id: string }).id) : String(x))
/** What to store when an item is dragged from one bucket to another. Multi-value cells swap only the dragged value. */
export function moveBucket(c: Column, item: Item, from: string, to: Bucket): unknown {
  if (!isMultiGroup(c) || to.key === NONE) return to.value
  const cur = Array.isArray(item.cells[c.key]) ? (item.cells[c.key] as unknown[]) : [], gone = c.type === 'people' ? from.split(':')[1] : from, add = to.value as unknown[]
  return [...cur.filter((x) => idOf(x) !== gone && !add.some((a) => idOf(a) === idOf(x))), ...add]
}
export const doneColumn = (columns: Column[]) => columns.find((c) => c.type === 'status' && options(c).some((o) => o.done))
export const isDone = (item: Item, columns: Column[]) => { const s = doneColumn(columns); return !!s && !!optionOf(s, item.cells[s.key])?.done }
/** Option ids only need to be unique within their column. */
export const newOptionId = () => `o_${Math.random().toString(36).slice(2, 9)}`
