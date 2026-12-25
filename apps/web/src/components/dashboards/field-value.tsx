'use client'
import type { Row } from '@/lib/api'
import type { FieldDef } from '@/lib/fields'
import { date, human } from '@/lib/format'
import { useFormat } from '@/components/charts'
import { Pill, StatusPill, UserAvatar } from '@/components/ui'
import { STATUS } from '@/lib/format'
export const rawOf = (row: Row, key: string): unknown => (row.cells && key in row.cells ? row.cells[key] : row.computed && key in row.computed ? row.computed[key] : row[key])
export const dateOf = (v: unknown): string | null => (typeof v === 'string' ? v.slice(0, 10) : v && typeof v === 'object' ? ((v as Record<string, string>).date ?? (v as Record<string, string>).start ?? null) : null)
const idsOf = (v: unknown): string[] => (Array.isArray(v) ? v.map((x) => (typeof x === 'object' && x ? (x as { id: string }).id : String(x))) : v ? [String(v)] : [])
/** One value of a board item or a record, read-only. */
export function FieldValue({ field, row }: { field: FieldDef; row: Row }) {
  const v = rawOf(row, field.key), fmt = useFormat(); if (v === null || v === undefined || v === '') return null
  switch (field.kind) {
    case 'number': return <>{fmt(Number(v), field.format)}</>
    case 'date': { const d = dateOf(v), end = typeof v === 'object' && v ? (v as { end?: string }).end : null; return <>{date(d)}{end && end !== d ? ` to ${date(end)}` : ''}</> }
    case 'bool': return <>{v ? 'Yes' : 'No'}</>
    case 'user': return <span className="flex items-center gap-1">{idsOf(v).slice(0, 4).map((id, _i, a) => <UserAvatar key={id} id={id} size={20} withName={a.length === 1} />)}</span>
    case 'option': return <span className="flex gap-1">{idsOf(v).map((x) => { const o = field.options?.find((y) => y.value === x); return o ? <Pill key={x} color={o.color}>{o.label}</Pill> : STATUS[x] ? <StatusPill key={x} status={x} /> : row[`${field.key}_label`] || row._labels?.[field.key] ? <Pill key={x} color={row[`${field.key}_color`] as string | undefined}>{String(row[`${field.key}_label`] ?? row._labels![field.key])}</Pill> : <span key={x}>{human(x)}</span> })}</span>
    case 'ref': return <>{row._labels?.[field.key] ?? ''}</>
    case 'list': return <span className="flex gap-1">{idsOf(v).map((x) => <Pill key={x}>{x}</Pill>)}</span>
    default: return <>{typeof v === 'object' ? String((v as { text?: string }).text ?? '') : String(v)}</>
  }
}
