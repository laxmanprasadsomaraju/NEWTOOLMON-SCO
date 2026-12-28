'use client'
/** The data model as people design it: tables, their fields, and the ways values travel between them. */
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { api, type Filter } from './api'
import type { ObjType, Ontology, Prop } from './ontology'

export type Effect = { converted?: number; cleared?: number; blank?: number; outside?: number; boards?: number }
export type Change = { type_key: string; type_name: string | null; field_key: string | null; action: string; before: Record<string, unknown> | null; after: Record<string, unknown> | null; effect: Effect; by?: string | null; source?: string; created_at?: string; batch?: string; id?: string }
export type Outcome = { changes: Change[]; boards: { id?: string; name: string; type: string }[]; waiting: { type: string; field: string; name: string }[] }
export type ModelAsk = { document?: unknown; template?: string; changes?: unknown[]; boards?: boolean; workspace_id?: string; folder?: string; beside?: string; remove?: boolean }
export type ModelInfo = { key: string; name: string; description: string; category: string; icon: string; types: { key: string; name: string; fields: number }[] }

export const useOntology = () => useQuery({ queryKey: ['ontology'], queryFn: () => api.get<Ontology>('/ontology'), staleTime: 60_000 })
export const previewModel = (a: ModelAsk) => api.post<Outcome>('/model/preview', a)
/** Writes to the model and refreshes whatever shows it. */
export function useModelWrite() {
  const qc = useQueryClient()
  return useMutation({ meta: { quiet: true }, mutationFn: (a: ModelAsk) => api.post<Outcome>('/model', a), onSuccess: () => Promise.all(['ontology', 'object_types', 'link_types', 'custom_fields', 'board', 'boards', 'folders', 'model-history', 'context'].map((k) => qc.invalidateQueries({ queryKey: [k] }))) })
}

const n = (x: number, one: string, more: string) => `${x} ${x === 1 ? one : more}`
/** What a change does to values already there, in words. The first list needs a second look. */
export function effectWords(e: Effect) {
  const loud: string[] = [], calm: string[] = []
  if (e.cleared) loud.push(`${n(e.cleared, 'value is', 'values are')} lost`); if (e.outside) loud.push(`${n(e.outside, 'value breaks', 'values break')} the new limits and ${e.outside === 1 ? 'stays' : 'stay'} until edited`); if (e.blank) loud.push(`${n(e.blank, 'record has', 'records have')} no value yet`)
  if (e.converted) calm.push(`${n(e.converted, 'value is', 'values are')} converted`); if (e.boards) calm.push(`changes ${n(e.boards, 'table', 'tables')}`); return { loud, calm }
}
export const total = (l: Change[]) => l.reduce<Effect>((a, c) => ({ converted: (a.converted ?? 0) + (c.effect.converted ?? 0), cleared: (a.cleared ?? 0) + (c.effect.cleared ?? 0), blank: (a.blank ?? 0) + (c.effect.blank ?? 0), outside: (a.outside ?? 0) + (c.effect.outside ?? 0), boards: Math.max(a.boards ?? 0, c.effect.boards ?? 0) }), {})
export function changeWords(c: Change) {
  const name = (c.after?.name ?? c.before?.name ?? c.field_key ?? '') as string, type = (c.type_name ?? c.type_key).replace(/_/g, ' '), had = c.before?.name as string | undefined, renamed = had && c.after?.name && had !== c.after.name
  switch (c.action) {
    case 'type_added': return `New table ${name}`; case 'type_removed': return `Table ${name} removed`; case 'type_changed': return `Table ${name} changed`; case 'link_added': return `New link “${name}”`; case 'link_changed': return `Link “${name}” changed`; case 'link_removed': return `Link “${name}” removed`
    default: { const v = c.action.endsWith('added') ? 'added' : c.action.endsWith('removed') ? 'removed' : renamed ? `renamed from ${had}` : 'changed'; return `${type.charAt(0).toUpperCase()}${type.slice(1)}: ${name} ${v}` }
  }
}

/** The record type and everything it is a kind of, nearest first. */
export function lineage(all: Ontology, key: string): ObjType[] { const out: ObjType[] = []; for (let o = all.objects.find((x) => x.key === key); o && !out.includes(o); o = all.objects.find((x) => x.key === o!.parent)) out.push(o); return out }
export const propsOf = (all: Ontology, key: string): Prop[] => { const seen = new Map<string, Prop>(); for (const o of lineage(all, key)) for (const p of o.properties) if (!seen.has(p.key)) seen.set(p.key, p); return [...seen.values()] }
export type Way = { value: string; label: string; /** Key of the type it leads to. */ to: string; back: boolean }
const INNER = new Set(['item', 'board', 'file'])
/** Links a value can be read across: from this kind of record to others, and back from what links here. */
export function waysFrom(all: Ontology, home: string): Way[] {
  const ups = lineage(all, home), me = ups[0], out: Way[] = []; if (!me) return out; const own = me.source === 'custom', of = (src: unknown) => all.objects.find((o) => o.source === src && o.source !== 'custom')?.key
  if (own) for (const p of propsOf(all, home)) { const to = p.type === 'object' ? (p.of as string) : p.type === 'record' ? of(p.of) : undefined; if (to) out.push({ value: p.key, label: p.name, to, back: false }) }
  else for (const l of all.links) if (l.builtin && l.from === home && l.via && !INNER.has(l.to)) out.push({ value: l.via, label: l.name, to: l.to, back: false })
  for (const t of all.objects) if (t.source === 'custom') for (const p of t.properties) if (own ? p.type === 'object' && ups.some((u) => u.key === p.of) : p.type === 'record' && p.of === me.source) out.push({ value: `${t.key}.${p.key}`, label: `${t.plural} (${p.name})`, to: t.key, back: true })
  if (!own) for (const l of all.links) if (l.builtin && l.to === home && l.via && !INNER.has(l.from)) { const f = all.objects.find((o) => o.key === l.from); if (f) out.push({ value: l.key, label: `${f.plural} (${l.name})`, to: l.from, back: true }) }
  return out
}
export type FieldOf = { value: string; label: string; type: string; choices?: { value: string; label: string }[] }
/** Fields a lookup can show or filter on. */
export function fieldsAt(all: Ontology, key: string): FieldOf[] {
  const l = propsOf(all, key).filter((p) => p.type !== 'json' && p.type !== 'button' && p.key !== 'name' && p.key !== 'position').map((p) => ({ value: p.key, label: p.name, type: p.type, choices: p.options?.map((o) => ({ value: o.id, label: o.label })) ?? (p.type === 'enum' && Array.isArray(p.of) ? p.of.map((x) => ({ value: x, label: x.replace(/_/g, ' ') })) : undefined) })); return [{ value: 'name', label: 'Name', type: 'text' }, ...l]
}
export type Look = { through?: string | null; field?: string | null; agg?: string | null; filter?: Filter | null }
