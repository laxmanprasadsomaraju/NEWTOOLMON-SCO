'use client'
import { ArrowDownRight, ArrowUpRight } from 'lucide-react'
import { useMembers } from '@/lib/data'
import type { FieldDef } from '@/lib/fields'
import { cn, human, pct } from '@/lib/format'
import { bucketLabel, measureKey, toChart, total, type Bucket, type LabelOf, type Result, type Settings, type WidgetType } from '@/lib/widgets'
import { Chart, useFormat, type ChartType } from '@/components/charts'
import { Pill } from '@/components/ui'

export type Drill = (raw: unknown, label: string) => void
type P = { type: WidgetType; title: string; settings: Settings; data: Result | { value?: unknown }; prev?: Result | { value?: unknown }; fields?: FieldDef[]; onDrill?: Drill }
/** Labels come from the server when it sends them; otherwise from what this page knows about the field. */
function useLabel(fields: FieldDef[] = [], s: Settings): { label: LabelOf; color: (field: string, v: unknown) => string | undefined } {
  const members = useMembers().data ?? []
  return {
    label: (field, v, row) => { const f = fields.find((x) => x.key === field), b = s.metric ? (['day', 'week', 'month', 'quarter', 'year'] as Bucket[]).find((x) => x === s.metric_group) : s.query?.group_by?.find((g) => g.field === field)?.bucket; if (row[`${field}_label`]) return String(row[`${field}_label`]); if (v === null || v === undefined || v === '') return `No ${f?.label.toLowerCase() ?? human(field).toLowerCase()}`; if (b) return bucketLabel(v, b); return f?.options?.find((o) => o.value === v)?.label ?? (f?.kind === 'user' ? members.find((m) => m.user_id === v)?.name : undefined) ?? (typeof v === 'boolean' ? (v ? 'Yes' : 'No') : String(v)) },
    color: (field, v) => fields.find((x) => x.key === field)?.options?.find((o) => o.value === v)?.color,
  }
}
/** A metric grouped `by month` answers with its date field as the column, so its groups are read from the answer. */
const groupsOf = (s: Settings, data: unknown) => (s.metric ? (s.metric_group ? ((data as Result).columns ?? []).map((c) => c.key).filter((k) => k !== 'value' && !k.endsWith('_label') && !k.endsWith('_color')).slice(0, 1) : []) : (s.query?.group_by ?? []).map((g) => g.field))
/** Money, percent… The widget's own choice wins, then the field's, then the server's. */
export function formatOf(s: Settings, data: Result | { value?: unknown; format?: string }, fields: FieldDef[] = []) { if (s.format) return s.format; const q = s.query; if (q && (q.measure.agg === 'count' || q.measure.agg === 'count_distinct')) return 'number'; const f = fields.find((x) => x.key === q?.measure.field)?.format; return f ?? ('columns' in data ? data.columns.find((c) => c.key === measureKey(data as Result))?.format : (data as { format?: string }).format) ?? 'number' }

export function MeasureView({ type, title, settings: s, data, prev, fields, onDrill }: P) {
  const { label, color } = useLabel(fields, s), fmt = useFormat(), f = formatOf(s, data, fields), groups = groupsOf(s, data)
  if (type === 'number') { const v = total(data), before = prev ? total(prev) : null, delta = before ? ((v - before) / Math.abs(before)) * 100 : null
    return <button data-action="dashboards.measure-views.nothing-in-the-period-before" disabled={!onDrill} onClick={() => onDrill?.(undefined, title)} className="flex h-full w-full flex-col justify-center px-1 text-left disabled:cursor-default"><span className="@container block w-full"><span className="block truncate text-[clamp(22px,17cqw,40px)] leading-tight font-semibold tracking-tight">{fmt(v, f)}</span></span>{prev && <span className="mt-1 flex items-center gap-1 text-xs text-ink-2">{delta === null ? 'Nothing in the period before' : <>{delta !== 0 && (delta > 0 ? <ArrowUpRight className="size-3.5" /> : <ArrowDownRight className="size-3.5" />)}<span className="font-medium text-ink">{pct(Math.abs(delta), 0)} {delta < 0 ? 'less' : delta > 0 ? 'more' : 'change'}</span> than {fmt(before, f)} before</>}</span>}</button> }
  if (type === 'progress') { const v = total(data), t = s.target ?? 100, p = t ? (v / t) * 100 : 0; return <div className="flex h-full flex-col justify-center gap-2 px-1"><p className="flex items-baseline gap-1.5"><span className="text-2xl font-semibold">{fmt(v, f)}</span><span className="text-sm text-ink-2">of {fmt(t, f)}</span><span className="ml-auto text-sm font-medium">{pct(p, 0)}</span></p><div role="meter" aria-label={title} aria-valuenow={Math.round(p)} aria-valuemin={0} aria-valuemax={100} className="h-2.5 overflow-hidden rounded-full bg-sunken"><div className="h-full rounded-full bg-accent" style={{ width: `${Math.max(0, Math.min(100, p))}%` }} /></div></div> }
  if (type === 'gauge') return <Gauge value={total(data)} target={s.target ?? 100} max={s.max} show={(v) => fmt(v, f, true)} title={title} />
  const res: Result = 'rows' in data ? data : { columns: [], rows: [] }; const c = toChart(res, groups, label)
  if (!res.rows.length || !c.rows.length) return <p className="grid h-full place-items-center text-sm text-ink-3">Nothing to show for this selection.</p>
  if (type === 'table') return <SummaryTable res={res} groups={groups} label={label} fmt={(v) => fmt(v, f)} head={(g) => fields?.find((x) => x.key === g)?.label ?? human(g)} onDrill={onDrill} />
  const colored = c.rows.map((r) => ({ ...r, _color: r._color ?? color(groups[0]!, r._raw) }) as Record<string, unknown>)
  if (type === 'battery') { const sum = colored.reduce((n, r) => n + Number(r.value), 0) || 1; return <div className="flex h-full flex-col justify-center gap-2.5 px-1"><div className="flex h-7 gap-0.5 overflow-hidden rounded-md">{colored.map((r, i) => <button data-action="dashboards.measure-views.press" key={i} disabled={!onDrill} onClick={() => onDrill?.(r._raw, String(r.label))} title={`${r.label}: ${fmt(r.value, f)}`} aria-label={`${r.label}: ${fmt(r.value, f)}, ${pct((Number(r.value) / sum) * 100, 0)}`} style={{ width: `${(Number(r.value) / sum) * 100}%`, background: (r._color as string) ?? 'var(--ink-3)' }} />)}</div><div className="flex flex-wrap gap-1 overflow-hidden">{colored.map((r, i) => <Pill key={i} color={r._color as string}>{String(r.label)} {pct((Number(r.value) / sum) * 100, 0)}</Pill>)}</div></div> }
  const ctype = (type === 'bar' && colored.length > 8 && !s.query?.group_by?.[0]?.bucket ? 'hbar' : type) as ChartType; const series = c.series.map((x) => ({ ...x, color: x.color }))
  // Colour bars only when the colours already mean something, such as a status.
  const byData = c.series.length === 1 && colored.some((r) => r._color) ? (r: Record<string, unknown>) => r._color as string | undefined : undefined
  return <Chart type={ctype} title={title} rows={colored} x="label" series={series} format={f} height="100%" colorBy={byData} onSelect={onDrill && ((r) => !r._other && onDrill(r._raw, String(r.label)))} />
}
function Gauge({ value, target, max, show, title }: { value: number; target: number; max?: number; show: (v: number) => string; title: string }) {
  const top = max && max > 0 ? max : Math.max(target * 1.25, value, 1), at = (v: number) => Math.PI * (1 - Math.max(0, Math.min(1, v / top))), pt = (a: number, r: number) => `${(100 + Math.cos(a) * r).toFixed(1)} ${(100 - Math.sin(a) * r).toFixed(1)}`
  const arc = (to: number) => `M${pt(Math.PI, 80)} A80 80 0 0 1 ${pt(at(to), 80)}`
  return <div role="meter" aria-label={title} aria-valuenow={value} aria-valuemin={0} aria-valuemax={top} className="flex h-full flex-col items-center justify-center"><svg viewBox="8 8 184 100" className="min-h-0 w-full max-w-64 flex-1"><path d={arc(top)} fill="none" stroke="var(--sunken)" strokeWidth="16" />{value > 0 && <path d={arc(value)} fill="none" stroke="var(--accent)" strokeWidth="16" />}<path d={`M${pt(at(target), 68)} L${pt(at(target), 92)}`} stroke="var(--ink)" strokeWidth="2.5" /><text x="100" y="94" textAnchor="middle" fontSize="24" fontWeight="640" fill="var(--ink)">{show(value)}</text></svg><p className="text-xs text-ink-2">Target {show(target)}</p></div>
}
function SummaryTable({ res, groups, label, fmt, head, onDrill }: { res: Result; groups: string[]; label: LabelOf; fmt: (v: unknown) => string; head: (g: string) => string; onDrill?: Drill }) {
  const v = measureKey(res), name = res.columns.find((c) => c.key === v)?.label ?? 'Total', only = groups.length === 1
  return <div className="h-full overflow-auto"><table className="w-full text-sm"><thead className="sticky top-0 bg-surface text-left text-xs text-ink-3"><tr className="border-b border-line">{groups.map((g) => <th key={g} className="h-8 px-2 font-medium">{head(g)}</th>)}<th className="px-2 text-right font-medium">{name === 'value' ? 'Total' : human(name)}</th></tr></thead><tbody>{res.rows.map((r, i) => <tr key={i} className={cn('h-8 border-b border-line last:border-0')}>{groups.map((g, k) => <td key={g} data-item={g} className="max-w-52 truncate px-2">{k === 0 && only && onDrill ? <button data-action="dashboards.measure-views.drill" className="hover:underline" onClick={() => onDrill(r[g], label(g, r[g], r))}>{label(g, r[g], r)}</button> : label(g, r[g], r)}</td>)}<td className="px-2 text-right">{fmt(r[v])}</td></tr>)}</tbody></table></div>
}
