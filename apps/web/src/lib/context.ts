/** The context catalogue: what the organisation's data is and means. The contract is docs/API.md, Context. */
export type Certified = { by?: string | null; at?: string; outdated?: boolean; by_agent?: boolean }
export type Person = { id: string; name: string | null }
type Said = { about?: string; about_from?: string; also?: string[]; owner?: Person | null; certified?: Certified | null }
export type CField = { ref: string; key: string; name: string; type: string; meaning?: string; meaning_from?: string; also?: string[]; choices?: { value: string; label: string; rows?: number; done?: boolean }[]; unit?: string; links_to?: string; worked_out?: string; personal?: boolean; filled?: number; lowest?: unknown; highest?: unknown; used_by?: string[]; certified?: Certified | null; formula?: { key: string; formula: string; kind?: string | null }; level?: 'record' | 'totals'; made_by?: string; /** Type of an outside field, as it is sent. */ kind?: string; unique?: boolean }
export type CSystem = Said & { ref: string; key: string; name: string; kind: string; link?: string; restricted: boolean; tables: number }
export type CTable = Said & { ref: string; kind: 'business' | 'board' | 'type' | 'outside'; system?: string; notice?: string; name: string; row: string; place?: string; url: string; rows?: number; changed_at?: string; weight: number; why?: string[]; field_count?: number; fields?: CField[]; can_edit?: boolean }
export type CMetric = Said & { ref: string; key: string; name: string; definition: string; source: string; format: string; used_by?: string[]; broken?: string }
export type CNote = { id: string; about: string; about_name?: string; kind: Kind; title?: string | null; body: string; synonyms: string[]; query?: unknown; origin: string; origin_name?: string | null; by?: string | null; updated_at: string; certified?: Certified | null; unconfirmed?: boolean }
export type Kind = 'description' | 'rule' | 'caution' | 'example' | 'term'
export type CWord = { word: string; means?: string; about?: string | null; about_name?: string | null; also?: string[]; from: string; note_id?: string; certified?: Certified }
export type Whole = { organisation: { name: string; currency: string; timezone: string; week_starts: string }; systems: CSystem[]; tables: CTable[]; metrics: CMetric[]; words: CWord[]; rules: CNote[]; examples: CNote[]; can_edit: boolean }
export type Flow = { kind: string; name: string; url?: string; how: string; at?: string }
export type Use = { kind: string; name: string; url: string; lead: boolean }
export type Full = CTable & { fields: CField[]; links: { name: string; other: string; other_name: string; out: boolean; id?: string; said?: string }[]; notes: CNote[]; metrics: CMetric[]; filled_by: Flow[]; used_by: Use[]; measured?: { measured_at?: string; newest_only?: boolean } }
export type LNode = { id: string; kind: string; name: string; url?: string; detail?: string }
export type Lineage = { ref: string; name: string; nodes: LNode[]; edges: { from: string; to: string; how: string }[] }
export type Gap = { kind: string; ref: string; name: string; worth: number; title: string; why: string; fix: string; draft?: string; note_id?: string }
export type Change = { id: string; note_id: string | null; about: string; about_name: string; kind: Kind | 'formula' | 'system' | 'table' | 'link'; action: string; before?: Was | null; after?: Was | null; origin: string; origin_name?: string | null; by?: string | null; at: string }
type Was = { body?: string; title?: string; formula?: string }
export type ImportRow = { n: number; what: string; name: string; action: 'add' | 'change' | 'same' | 'unclear' | 'skip'; here?: string; now?: string; then?: string; why: string; candidates?: { ref: string; name: string }[] }
export type Preview = { format: string; stamp: string; counts: Record<ImportRow['action'], number>; rows: ImportRow[]; shortened?: string; /** Tables that aren't here. */ unknown?: { name: string; fields: number }[]; done?: { added: number; changed: number } }

/** Steps before (negative) and after (positive) the thing asked about, for a picture read from left to right. */
export function columns(l: Lineage): { n: LNode; col: number }[] {
  const col = new Map([[l.ref, 0]])
  const go = (dir: 1 | -1) => { let now = [l.ref]; for (let d = 1; now.length; d++) { const next: string[] = []; for (const e of l.edges) { const [a, b] = dir > 0 ? [e.from, e.to] : [e.to, e.from]; if (now.includes(a) && !col.has(b)) { col.set(b, d * dir); next.push(b) } } now = next } }
  go(-1); go(1); return l.nodes.filter((n) => col.has(n.id)).map((n) => ({ n, col: col.get(n.id)! })).sort((a, b) => a.col - b.col)
}
/** Which changes can be taken back: a change goes back to the text before it, a first text is removed while it is still there. */
export function undo(all: Change[], h: Change): 'restore' | 'remove' | null {
  if (h.before) return h.kind === 'formula' && h.action === 'removed' ? null : 'restore'; if (!h.note_id) return null
  return h.action === 'added' && !all.some((x) => x.note_id === h.note_id && x.action === 'removed') ? 'remove' : null
}
/** Tables and fields that answer to some words, the closest name first. */
export function search(tables: CTable[], q: string): CTable[] {
  const w = q.toLowerCase().split(/\s+/).filter(Boolean); if (!w.length) return tables
  const rank = (t: CTable) => { const name = t.name.toLowerCase(), all = [name, t.row, t.about, t.place, ...(t.also ?? [])].join(' ').toLowerCase(); return !w.every((x) => all.includes(x)) ? 0 : name.startsWith(w[0]!) ? 3 : w.every((x) => name.includes(x)) ? 2 : 1 }
  return tables.map((t) => ({ t, r: rank(t) })).filter((x) => x.r).sort((a, b) => b.r - a.r).map((x) => x.t)
}
