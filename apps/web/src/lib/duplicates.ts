import { human } from './format'
export type Reason = { field: string; text: string }
export type Level = 'certain' | 'likely' | 'possible'
export type Side = { id: string; title: string | null; url: string; created_at?: string; details?: { field: string; text: string }[] }
export type Pair = { id: string; resource: string; a: Side; b: Side; score: number; level: Level; reasons: Reason[]; can_merge: boolean; dismissed_at: string | null; dismissed_by: string | null }
export type Similar = Side & { score: number; level: Level; exact: string[]; reasons: Reason[] }
export type Summary = { open: number; data: { resource: string; label: string; open: number; certain: number; dismissed: number; waiting: number; scanned_at: string | null; enabled: boolean; can_merge: boolean }[] }
export type FieldPair = { field: string; keep: unknown; remove: unknown; keep_text?: string | null; remove_text?: string | null; result: unknown; same: boolean }
export type Merge = { id: string; resource: string; title: string | null; into: Side; by: string | null; created_at: string; undo_until: string | null; undone_at: string | null; can_undo: boolean }
export type MergePreview = { keep: Side; remove: Side; fields: FieldPair[]; moved: { table: string; label: string; count: number }[]; warnings: string[]; blockers: string[]; undo_days: number; merge_id?: string }
export const COVERED = ['companies', 'contacts', 'products', 'deals', 'projects']
export const LEVEL: Record<Level, { label: string; color: string }> = { certain: { label: 'Certain', color: '#0f6b56' }, likely: { label: 'Likely', color: '#c2571a' }, possible: { label: 'Possible', color: '#6f7872' } }
export const why = (r: Reason[]) => r.map((x) => x.text).join(', ')
export const fieldLabel = (f: string) => human(f.replace(/^custom\./, '').replace(/_id$/, ''))
const same = (a: unknown, b: unknown) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null)
export type Pick = 'keep' | 'remove' | 'both'
/** What can be chosen for a field, and what the engine suggests. “Both” is there when it joined the two. */
export function choices(f: FieldPair): { options: Pick[]; suggested: Pick } {
  if (same(f.result, f.keep)) return { options: ['keep', 'remove'], suggested: 'keep' }
  return same(f.result, f.remove) ? { options: ['keep', 'remove'], suggested: 'remove' } : { options: ['keep', 'remove', 'both'], suggested: 'both' }
}
export const picked = (f: FieldPair, p: Pick) => (p === 'keep' ? f.keep : p === 'remove' ? f.remove : f.result)
/** Only what differs from the suggestion is sent; custom fields travel together. */
export function mergeValues(fields: FieldPair[], picks: Record<string, Pick>) {
  const out: Record<string, unknown> = {}, custom: Record<string, unknown> = {}
  for (const f of fields) { const p = picks[f.field]; if (!p || p === choices(f).suggested) continue; const v = picked(f, p) ?? null; if (f.field.startsWith('custom.')) custom[f.field.slice(7)] = v; else out[f.field] = v }
  return Object.keys(custom).length ? { ...out, custom } : out
}
export function show(v: unknown, text?: string | null): string {
  if (text) return text; if (v === null || v === undefined || v === '') return ''
  if (Array.isArray(v)) return v.map((x) => show(x)).join(', '); if (typeof v === 'boolean') return v ? 'Yes' : 'No'
  return typeof v === 'object' ? Object.values(v).filter(Boolean).map((x) => show(x)).join(', ') : String(v)
}
