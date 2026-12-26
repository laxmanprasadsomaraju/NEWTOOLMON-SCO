/** What the assistant answers, as the engine sends it. The words of an answer are data: nothing in them is ever run or loaded. */
import { create } from 'zustand'

export type Check = { kind: 'figure' | 'source' | 'link'; text: string }
export type Source = { n: number; tool: string; title: string; args: Record<string, unknown>; cited?: boolean }
export type Card = { kind: 'dashboard' | 'report' | 'request' | 'done'; name: string; id?: string | null; /** The name of the page this changes, as it is now. */ changes?: string | null; definition?: Record<string, unknown>; kept?: boolean }
export type Turn = { id: string; chat_id: string; question: string; answer: string; sources: Source[]; cards: Card[]; checks: Check[]; status: 'running' | 'done' | 'stopped' | 'failed' | 'limit'; doing: string | null; error: string | null; model: string; created_at: string }
export type Chat = { id: string; title: string; last_at: string; questions?: number; running?: boolean; turns?: Turn[] }
export type Limits = { enabled: boolean; own_keys: boolean; month_tokens: number | null; month_cost: number | null; person_tokens: number | null; person_cost: number | null; question_steps: number; question_seconds: number; question_tokens: number; question_cost: number | null; keep_questions: boolean; log_days: number; chat_days: number | null }
export type Connection = { provider: string; address: string; has_key: boolean; model: string; price_in: number | null; price_out: number | null; tested_at: string | null; test_error: string | null }
export type Settings = { enabled: boolean; ready: boolean; agent: string | null; own_keys: boolean; sends_to: { provider: string; host: string; model: string; own_key: boolean } | null; keep_questions: boolean; log_days: number; chat_days: number | null; used: { tokens: number; cost: string }; person_tokens: number | null; person_cost: number | null; own: Connection | null; providers: { key: string; name: string; address: string; needs_key: boolean }[]; can_change: boolean; settings?: Limits; connection?: Connection | null; everyone?: { tokens: number; cost: string }; priced?: boolean }

/** The panel beside every page. What is typed stays while it is closed. */
export const usePanel = create<{ open: boolean; chat: string | null; draft: string }>(() => ({ open: false, chat: null, draft: '' }))
export const openAssistant = (draft?: string) => usePanel.setState(draft ? { open: true, draft, chat: null } : { open: true })

// ── which page is open ──
const UUID = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', ONE = new RegExp(`^/(companies|projects|documents|items|boards|docs|canvas|dashboards|agreements|rooms)/(${UUID})(?:[/?#]|$)`)
const KIND: Record<string, string> = { companies: 'company', projects: 'project', documents: 'document', items: 'item', boards: 'board', docs: 'doc', canvas: 'doc', dashboards: 'dashboard', agreements: 'agreement', rooms: 'room' }
export type Here = { path: string; type?: string; id?: string }
/** What "this" means: the record the page is about, if it is about one. */
export function hereOf(href: string): Here {
  const path = href.slice(0, 300), one = ONE.exec(href); if (one) return { path, type: KIND[one[1]!], id: one[2] }
  const q = new URLSearchParams(href.split('?')[1]?.split('#')[0]); for (const type of ['deal', 'contact', 'retainer', 'goal']) { const id = q.get(type); if (id && new RegExp(`^${UUID}$`).test(id)) return { path, type, id } }
  return { path }
}

// ── the words of an answer ──
export type Inline = { t: 'text' | 'bold' | 'em' | 'code'; s: string } | { t: 'record'; s: string; type: string; id: string } | { t: 'source'; n: number[] }
export type Block = { t: 'p' | 'h'; s: string } | { t: 'ul' | 'ol'; items: string[]; start?: number } | { t: 'code'; s: string } | { t: 'table'; head: string[]; rows: string[][] }
const cells = (l: string) => l.trim().replace(/^\||\|$/g, '').split(/(?<!\\)\|/).map((c) => c.trim().replace(/\\\|/g, '|')), RULE = /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/, ITEM = /^\s*[-*•]\s+(.*)$/, NTH = /^\s*(\d{1,3})[.)]\s+(.*)$/
/** Only what an answer needs: paragraphs, headings, lists, tables and code. */
export function blocks(md: string): Block[] {
  const l = md.replace(/\r/g, '').split('\n'), out: Block[] = []; let i = 0
  while (i < l.length) {
    const s = l[i]!; if (!s.trim()) { i++; continue }
    if (/^\s*```/.test(s)) { const b: string[] = []; for (i++; i < l.length && !/^\s*```/.test(l[i]!); i++) b.push(l[i]!); i++; out.push({ t: 'code', s: b.join('\n') }); continue }
    const h = /^\s*#{1,6}\s+(.*)$/.exec(s); if (h) { out.push({ t: 'h', s: h[1]! }); i++; continue }
    if (s.includes('|') && RULE.test(l[i + 1] ?? '')) { const head = cells(s), rows: string[][] = []; for (i += 2; i < l.length && l[i]!.includes('|'); i++) rows.push(cells(l[i]!)); out.push({ t: 'table', head, rows }); continue }
    const kind = ITEM.test(s) ? 'ul' : NTH.test(s) ? 'ol' : null
    if (kind) { const items: string[] = [], re = kind === 'ul' ? ITEM : NTH, start = kind === 'ol' ? Number(NTH.exec(s)![1]) : undefined; for (; i < l.length && l[i]!.trim(); i++) { const m = re.exec(l[i]!); if (m) items.push(m.at(-1)!); else if (/^\s+/.test(l[i]!) && !ITEM.test(l[i]!) && !NTH.test(l[i]!)) items[items.length - 1] += ` ${l[i]!.trim()}`; else if (ITEM.test(l[i]!) || NTH.test(l[i]!)) { if (/^\s{2,}/.test(l[i]!)) items.push((ITEM.exec(l[i]!) ?? NTH.exec(l[i]!))!.at(-1)!); else break } else break } out.push({ t: kind, items, start }); continue }
    const p = [s.trim()]; for (i++; i < l.length && l[i]!.trim() && !/^\s*(#{1,6}\s|```)/.test(l[i]!) && !ITEM.test(l[i]!) && !NTH.test(l[i]!) && !(l[i]!.includes('|') && RULE.test(l[i + 1] ?? '')); i++) p.push(l[i]!.trim()); out.push({ t: 'p', s: p.join('\n') })
  }
  return out
}
const TOKEN = new RegExp(`\`([^\`\\n]+)\`|!\\[([^\\]\\n]*)\\]\\(([^)\\s]*)[^)]*\\)|\\[([^\\]\\n]*)\\]\\(([^)\\s]*)[^)]*\\)|\\[(S\\d+(?:\\s*,\\s*S\\d+)*)\\]|\\*\\*([^*\\n]+)\\*\\*|(?<![\\w*])\\*([^*\\s][^*\\n]*)\\*(?![\\w*])`, 'g'), REF = new RegExp(`^([a-z_]+):(${UUID})$`, 'i')
/** Records become links into the product. A picture or an address outside stays words: following it could carry something away. */
export function inlines(s: string): Inline[] {
  const out: Inline[] = []; let at = 0; const text = (x: string) => { if (x) out.push({ t: 'text', s: x }) }
  for (const m of s.matchAll(TOKEN)) {
    text(s.slice(at, m.index)); at = m.index + m[0].length
    if (m[1] !== undefined) out.push({ t: 'code', s: m[1] }); else if (m[2] !== undefined) text(m[2] || 'picture')
    else if (m[4] !== undefined) { const r = REF.exec(m[5]!); if (r) out.push({ t: 'record', s: m[4] || r[1]!, type: r[1]!, id: r[2]!.toLowerCase() }); else text(m[5] && m[5] !== m[4] ? `${m[4]} (${m[5]})` : m[4]!) }
    else if (m[6] !== undefined) out.push({ t: 'source', n: m[6].split(',').map((x) => Number(x.trim().slice(1))) }); else if (m[7] !== undefined) out.push(...inlines(m[7]).map((x) => (x.t === 'text' ? { t: 'bold' as const, s: x.s } : x))); else out.push({ t: 'em', s: m[8]! })
  }
  text(s.slice(at)); return out
}
/** Splits a text at the figures that were found in no source. */
export function marks(s: string, figures: string[]): { s: string; bad: boolean }[] {
  if (!figures.length) return [{ s, bad: false }]
  const re = new RegExp(`(?<![\\w.,])(?:${[...figures].sort((a, b) => b.length - a.length).map((f) => f.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})(?![\\w]|[.,]\\d)`, 'g'), out: { s: string; bad: boolean }[] = []; let at = 0
  for (const m of s.matchAll(re)) { if (m.index > at) out.push({ s: s.slice(at, m.index), bad: false }); out.push({ s: m[0], bad: true }); at = m.index + m[0].length } if (at < s.length) out.push({ s: s.slice(at), bad: false })
  return out
}

// ── sources and previews ──
type Obj = Record<string, unknown>
const HIDE = /(^_)|(_id$)|(_label$)|^(id|org_id|created_by|version|position|color|icon|seq|settings|custom|deleted_at)$/, obj = (v: unknown): v is Obj => !!v && typeof v === 'object' && !Array.isArray(v)
export type Shown = { cols: { key: string; label: string; format?: string }[]; rows: Obj[]; facts: [string, unknown][]; total?: number }
/** Whatever a tool gave back, as one table and a few facts beside it. */
export function shown(data: unknown): Shown {
  const top = obj(data) && obj(data.data) && !Array.isArray(data.data) ? { ...data, ...data.data } : data, list = Array.isArray(top) ? top : obj(top) ? (['rows', 'data', 'results', 'items', 'records', 'matches'].map((k) => (top as Obj)[k]).find((v) => Array.isArray(v) && v.length) ?? Object.values(top).filter((v): v is Obj[] => Array.isArray(v) && obj(v[0])).sort((a, b) => Number('id' in b[0]!) - Number('id' in a[0]!) || b.length - a.length)[0]) : undefined
  const rows = (Array.isArray(list) ? list : []).filter(obj), named = obj(top) && Array.isArray(top.columns) ? top.columns.filter(obj).filter((c) => typeof c.key === 'string') : []
  const keys = [...new Set(rows.slice(0, 20).flatMap((r) => Object.keys(r)))], says = (k: string) => rows.some((r) => { const v = cell(r, k); return v !== null && v !== undefined && v !== '' && !obj(v) && !Array.isArray(v) })
  const own = keys.filter((k) => (!HIDE.test(k) || (/_id$/.test(k) && rows.some((r) => cell(r, k) !== r[k]))) && says(k)).sort((a, b) => Number(!/^(name|title|number|subject)$/.test(a)) - Number(!/^(name|title|number|subject)$/.test(b)))
  const cols = named.length ? named.map((c) => ({ key: String(c.key), label: String(c.label ?? c.key), format: c.format as string | undefined })) : own.slice(0, 7).map((k) => ({ key: k, label: k.replace(/_id$/, '').replace(/_/g, ' ') }))
  const facts = obj(top) ? Object.entries(top).filter(([k, v]) => !HIDE.test(k) && v !== null && v !== '' && (typeof v !== 'object') && !['limit', 'offset'].includes(k)).slice(0, 24) : []
  return { cols, rows, facts, total: obj(top) && typeof top.total === 'number' ? top.total : undefined }
}
export function cell(r: Obj, k: string): unknown { const l = obj(r._labels) ? r._labels[k] : undefined, own = r[`${k}_label`] ?? r[`${k.replace(/_id$/, '')}_name`]; return l ?? own ?? r[k] }
export type Placed = { id: string; type: string; title?: string; settings: Obj; x: number; y: number; w: number; h: number }
/** A definition may leave out where things go. Then they stand in reading order, as many beside each other as fit in twelve columns. */
export function placed(widgets: unknown): Placed[] {
  let x = 0, y = 0, tall = 0
  return (Array.isArray(widgets) ? widgets : []).filter(obj).map((o, i) => {
    const w = Math.min(12, Math.max(2, Number(o.w) || (o.type === 'number' ? 3 : 6))), h = Math.max(1, Number(o.h) || (o.type === 'number' ? 2 : 4)), has = typeof o.x === 'number' && typeof o.y === 'number'
    if (!has && x + w > 12) { x = 0; y += tall; tall = 0 }
    const p = { ...o, id: String(i), type: String(o.type), settings: obj(o.settings) ? o.settings : {}, x: has ? Number(o.x) : x, y: has ? Number(o.y) : y, w, h } as Placed; if (has) { y = Math.max(y, p.y + h); x = 0; tall = 0 } else { x += w; tall = Math.max(tall, h) } return p
  })
}
/** Reads an answer while it is written. Gives back how to stop listening. */
export function follow(id: string, on: (t: Turn) => void): () => void {
  const es = new EventSource(`/api/v1/assistant/turns/${id}/stream`); es.onmessage = (e) => { const t = JSON.parse(e.data) as Turn; on(t); if (t.status !== 'running') es.close() }
  return () => es.close()
}
/** What some prices in dollars look like: small ones keep the digits that matter. */
export const dollars = (x: number | string | null | undefined) => { if (x === null || x === undefined) return '–'; const v = Number(x); return `$${v !== 0 && Math.abs(v) < 0.1 ? v.toFixed(4).replace(/0+$/, '').replace(/\.$/, '.00') : v.toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })}` }
/** Who reads the questions, for a sentence: a server of one's own has only its address. */
export const goesTo = (provider: string, host: string) => (provider === 'Another address' ? host : `${provider} at ${host}`)
