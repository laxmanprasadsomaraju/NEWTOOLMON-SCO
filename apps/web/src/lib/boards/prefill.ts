/** Answers carried in a form's address: `?Company=Acme&Kind=Bug`. People can still change them. */
import { asList, isEmpty, options, parseCell } from './cells'
import { NO_NAMES, type Column } from './types'

type Asked = { key: string; label: string; col?: Pick<Column, 'key' | 'name' | 'type' | 'settings'> }
export type Prefilled = { values: Record<string, unknown>; texts: Record<string, string> }
/** Reads what fits a question, by its key or its words. Anything else in the address is ignored. */
export function prefilled(qs: Asked[], search: string): Prefilled {
  const p = new Map([...new URLSearchParams(search)].map(([k, v]) => [k.trim().toLowerCase(), v.slice(0, 5000)])), out: Prefilled = { values: {}, texts: {} }
  for (const q of qs) {
    const t = p.get(q.key.toLowerCase()) ?? p.get(q.label.trim().toLowerCase()); if (!t?.trim()) continue
    const r = q.col ? parseCell(q.col as Column, t, NO_NAMES) : { ok: true as const, value: t }; if (!r.ok || isEmpty(r.value)) continue
    out.values[q.key] = r.value; out.texts[q.key] = t
  }
  return out
}
/** The same thing backwards: the address that opens the form with these answers. */
export function prefillUrl(url: string, qs: Asked[], values: Record<string, unknown>): string {
  const p = new URLSearchParams()
  for (const q of qs) { const v = values[q.key]; if (!isEmpty(v)) { const t = words(q, v); if (t) p.set(q.key, t) } }
  const s = p.toString(); return s ? `${url}${url.includes('?') ? '&' : '?'}${s}` : url
}
function words(q: Asked, v: unknown): string {
  const o = v as { date?: string; time?: string; start?: string; end?: string; address?: string; url?: string }
  switch (q.col?.type) {
    case 'status': case 'dropdown': return asList(v).map((id) => options(q.col as Column).find((x) => x.id === id)?.label).filter(Boolean).join(', ')
    case 'date': return [o.date, o.time].filter(Boolean).join(' ')
    case 'timeline': return `${o.start} – ${o.end}`
    case 'week': return o.start ?? ''
    default: return typeof v === 'object' ? o.url ?? o.address ?? '' : String(v)
  }
}
