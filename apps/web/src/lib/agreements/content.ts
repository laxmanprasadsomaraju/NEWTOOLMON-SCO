import type { JSONContent } from '@tiptap/react'
import type { Row } from '@/lib/api'
/** Variables a document may use. Anything written in braces and not listed here blocks sending. */
export const VARIABLES: { group: string; items: { key: string; label: string }[] }[] = [
  { group: 'Client', items: [{ key: 'company.name', label: 'Company name' }, { key: 'company.address', label: 'Company address' }, { key: 'company.vat_number', label: 'Company tax number' }, { key: 'contact.name', label: 'Contact name' }, { key: 'contact.email', label: 'Contact email' }] },
  { group: 'Deal and project', items: [{ key: 'deal.name', label: 'Deal name' }, { key: 'deal.value', label: 'Deal value' }, { key: 'project.name', label: 'Project name' }] },
  { group: 'Quote', items: [{ key: 'document.number', label: 'Quote number' }, { key: 'document.total', label: 'Quote total' }] },
  { group: 'You', items: [{ key: 'org.name', label: 'Your organisation' }, { key: 'owner.name', label: 'Owner name' }, { key: 'today', label: 'Today’s date' }] },
]
export const VAR = /\{\{\s*([a-z][a-z0-9_.]*)\s*\}\}/gi
export function walk(n: JSONContent | null | undefined, f: (n: JSONContent) => void) { if (!n) return; f(n); n.content?.forEach((c) => walk(c, f)) }
export const textOf = (n: JSONContent | null | undefined) => { let s = ''; walk(n, (x) => { if (x.type === 'text') s += x.text ?? ''; else if (x.type === 'paragraph' || x.type === 'heading') s += '\n' }); return s.trim() }
export function variablesIn(doc: JSONContent | null | undefined): string[] { const out = new Set<string>(); walk(doc, (n) => { if (n.type === 'text') for (const m of (n.text ?? '').matchAll(VAR)) out.add(m[1]!.toLowerCase()) }); return [...out] }
export const customKeys = (doc: JSONContent | null | undefined) => variablesIn(doc).filter((k) => k.startsWith('custom.')).map((k) => k.slice(7))
export function nodeIds(doc: JSONContent | null | undefined): string[] { const out: string[] = []; walk(doc, (n) => { if (n.type === 'field' && n.attrs?.id) out.push(String(n.attrs.id)) }); return out }
export const hasNode = (doc: JSONContent | null | undefined, type: string) => { let y = false; walk(doc, (n) => { if (n.type === type) y = true }); return y }
export type Known = Partial<Record<'company' | 'contact' | 'deal' | 'project' | 'document' | 'org' | 'owner' | 'agreement', Row | null>> & { custom?: Record<string, unknown>; today: string }
/** What a variable will say, for the preview while writing. The engine fills them in for real. */
export function lookup(key: string, k: Known): string | null {
  if (key === 'today') return k.today; const [a, b] = key.split('.'); if (a === 'custom') { const v = k.custom?.[b ?? '']; return v === undefined || v === null || v === '' ? null : String(v) }
  const v = (k[a as 'company'] as Row | null | undefined)?.[b ?? '']; if (v === undefined || v === null || v === '') return null
  return typeof v === 'object' ? Object.values(v).filter(Boolean).join(', ') || null : String(v)
}
export const EMPTY: JSONContent = { type: 'doc', content: [{ type: 'paragraph' }] }
