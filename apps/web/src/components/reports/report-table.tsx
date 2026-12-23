'use client'
import { ArrowDown, ArrowUp } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import type { Row } from '@/lib/api'
import { cn, date, hm, human, money, num, pct } from '@/lib/format'
import { rowTarget } from '@/lib/reports'
import type { ReportData } from '@/components/projects/projects-page'

export const show = (v: unknown, f: string, c: string): string => (v === null || v === undefined || v === '' ? '–' : f === 'money' ? money(v, c) : f === 'percent' ? pct(v) : f === 'hours' ? num(v, 1) : f === 'minutes' ? hm(v) : f === 'number' ? num(v) : f === 'date' ? date(String(v)) : label(String(v)))
/** Months and days come as ISO strings; everything else is already a name. */
export const label = (s: string) => (/^\d{4}-\d\d$/.test(s) ? date(`${s}-01`, 'MMM yyyy') : /^\d{4}-\d\d-\d\d$/.test(s) ? date(s) : /^[a-z]+(_[a-z]+)+$/.test(s) ? human(s) : s)
export function ReportTable({ data, currency, group }: { data: ReportData; currency: string; group: string }) {
  const [sort, setSort] = useState<{ key: string; desc: boolean } | null>(null); const numeric = (f: string) => !['text', 'date'].includes(f); const rows = sort ? [...data.rows].sort((a, b) => { const x = a[sort.key], y = b[sort.key]; const r = x === y ? 0 : x === null || x === undefined ? -1 : y === null || y === undefined ? 1 : typeof x === 'number' && typeof y === 'number' ? x - y : String(x).localeCompare(String(y), undefined, { numeric: true }); return sort.desc ? -r : r }) : data.rows; const [n, setN] = useState(200)
  return <div className="card overflow-x-auto"><table className="w-full text-sm"><thead><tr className="border-b border-line text-xs text-ink-3">{data.columns.map((c) => { const on = sort?.key === c.key; return <th key={c.key} aria-sort={on ? (sort.desc ? 'descending' : 'ascending') : undefined} className={cn('h-9 px-3 font-medium whitespace-nowrap', numeric(c.format) ? 'text-right' : 'text-left')}><button className="inline-flex items-center gap-1 hover:text-ink" onClick={() => setSort(on ? (sort.desc === numeric(c.format) ? { key: c.key, desc: !sort.desc } : null) : { key: c.key, desc: numeric(c.format) })}>{c.label}{on && (sort.desc ? <ArrowDown className="size-3" /> : <ArrowUp className="size-3" />)}</button></th> })}</tr></thead>
    <tbody>{rows.slice(0, n).map((r: Row, i) => { const to = rowTarget(group, r.id ?? r.document_id); return <tr key={r.id ?? i} className="h-10 border-b border-line last:border-0">{data.columns.map((c, k) => <td key={c.key} className={cn('max-w-72 truncate px-3', numeric(c.format) ? 'text-right whitespace-nowrap' : 'text-left', k === 0 ? 'font-medium' : 'text-ink-2', numeric(c.format) && Number(r[c.key]) < 0 && 'text-danger')}>{k === 0 && to ? <Link className="hover:underline" href={to}>{show(r[c.key], c.format, currency)}</Link> : show(r[c.key], c.format, currency)}</td>)}</tr> })}</tbody>
    {Object.keys(data.totals ?? {}).length > 0 && data.rows.length > 1 && <tfoot><tr className="h-11 border-t border-line-strong font-semibold">{data.columns.map((c, k) => <td key={c.key} className={cn('px-3 whitespace-nowrap', numeric(c.format) && 'text-right')}>{k === 0 ? 'Total' : c.key in data.totals ? show(data.totals[c.key], c.format, currency) : ''}</td>)}</tr></tfoot>}</table>{rows.length > n && <button className="h-10 w-full border-t border-line text-sm text-accent hover:bg-hover" onClick={() => setN(n + 500)}>Show more ({rows.length - n} left)</button>}</div>
}
