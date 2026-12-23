import type { Row } from './api'
import type { Field, Resource } from './data'
import { human } from './format'
const HIDDEN = new Set(['json', 'uuid', 'long', 'tags', 'refs'])
/** Columns worth showing for any record type: its title first, then required fields, then the rest. */
export function browseColumns(r: Resource, max = 7): string[] {
  const ok = r.fields.filter((f) => !HIDDEN.has(f.type) && f.name !== r.title && f.name !== 'position'), title = r.fields.some((f) => f.name === r.title) ? [r.title] : []
  return [...title, ...ok.filter((f) => f.required), ...ok.filter((f) => !f.required)].map((f) => (typeof f === 'string' ? f : f.name)).slice(0, max)
}
/** A form can't ask for raw JSON, so types that need some are created on their own pages. */
export const canCreateHere = (r: Resource) => r.can_write && !r.fields.some((f) => f.required && !f.readonly && (f.type === 'json' || f.type === 'uuid'))
export const titleOf = (r: Resource, row: Row) => row._labels?.[r.title] ?? (r.title === 'id' || !row[r.title] ? human(r.singular) : String(row[r.title]))
export const csvValue = (f: Field, row: Row): unknown => { const v = row[f.name]; return row._labels?.[f.name] ?? (v !== null && typeof v === 'object' ? JSON.stringify(v) : v) }
