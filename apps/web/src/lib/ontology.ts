import type { Filter } from './api'
import type { Resource } from './data'
export type Prop = { key: string; name: string; type: string; of?: string | string[]; required?: boolean; readonly?: boolean; source?: string; column_id?: string; options?: { id: string; label: string; color: string; done?: boolean; position?: number }[]; multiple?: boolean; on_delete?: string; through?: string; field?: string; agg?: string; filter?: Filter; expression?: string; unique?: boolean; min?: number | string; max?: number | string; unit?: string; decimals?: number; pattern?: string; hint?: string; default?: unknown; description?: string }
export type ObjType = { key: string; name: string; plural: string; icon: string | null; color: string | null; description: string | null; synonyms: string[]; certified: boolean; source: string; module?: string; parent?: string | null; id?: string; boards?: { id: string; name: string }[]; properties: Prop[]; count: number | null }
export type LinkType = { key: string; name: string; inverse_name: string; from: string; to: string; cardinality: string; builtin: boolean; via: string | null; description?: string | null }
export type Ontology = { objects: ObjType[]; links: LinkType[] }
/** Areas of the product, each with a hue that stays the same everywhere types are drawn. */
export const AREAS: Record<string, { label: string; color: string }> = { work: { label: 'Work', color: '#2f7de1' }, crm: { label: 'Clients', color: '#c2571a' }, projects: { label: 'Projects', color: '#0f6b56' }, resourcing: { label: 'People', color: '#8a4fd0' }, time: { label: 'Time', color: '#1a97a6' }, finance: { label: 'Finance', color: '#b98900' }, onboarding: { label: 'Onboarding', color: '#5a8f29' }, ontology: { label: 'Meaning', color: '#d13f7f' }, admin: { label: 'Administration', color: '#6f7872' }, custom: { label: 'Your types', color: '#5b6ad6' } }
export const areaOf = (o: ObjType) => (o.source === 'custom' ? 'custom' : o.module ?? 'work')
export const colorOf = (o?: ObjType) => (o ? o.color ?? AREAS[areaOf(o)]?.color ?? '#6f7872' : '#6f7872')
export const slugOf = (s: string) => s.toLowerCase().normalize('NFKD').replace(/[^a-z0-9]+/g, '_').replace(/^[^a-z]+|_+$/g, '').slice(0, 63)
export const CARDINALITY = [{ value: 'one_one', label: 'One to one' }, { value: 'one_many', label: 'One to many' }, { value: 'many_one', label: 'Many to one' }, { value: 'many_many', label: 'Many to many' }]
/** What the explorer draws: chosen areas, plus direct neighbours of the selected type so its links are never cut off. */
export function visibleTypes(o: Ontology, areas: Set<string>, q: string, selected: string | null): Ontology {
  const t = q.trim().toLowerCase(), hit = (x: ObjType) => !t || [x.name, x.plural, ...x.synonyms].some((s) => s.toLowerCase().includes(t)), keep = new Set(o.objects.filter((x) => areas.has(areaOf(x)) && hit(x)).map((x) => x.key))
  if (selected) { keep.add(selected); for (const l of o.links) { if (l.from === selected) keep.add(l.to); if (l.to === selected) keep.add(l.from) } }
  return { objects: o.objects.filter((x) => keep.has(x.key)), links: o.links.filter((l) => keep.has(l.from) && keep.has(l.to)) }
}
export const linksOf = (o: Ontology, key: string) => o.links.filter((l) => l.from === key || l.to === key)
export const readableType = (p: Prop, resources: Resource[] = []) => (p.type === 'ref' || p.type === 'refs' ? `${p.type === 'refs' ? 'Several ' : ''}${resources.find((r) => r.key === p.of)?.label ?? String(p.of ?? 'record')}` : ({ object: 'Link', record: 'Link', lookup: 'Lookup', formula: 'Formula', people: 'Person', location: 'Place', int: 'Whole number', num: 'Number', pct: 'Percent', bool: 'Yes or no', long: 'Long text', tags: 'Labels', enum: 'Choice', datetime: 'Date and time' } as Record<string, string>)[p.type] ?? p.type.replace(/_/g, ' ').replace(/^./, (c) => c.toUpperCase()))
