'use client'
import { useMemo, useState } from 'react'
import { chartData } from '@/lib/boards/aggregate'
import { GROUPABLE, groupKeys, isDateLike, isNumeric, NONE, spanOf } from '@/lib/boards/cells'
import type { ChartSettings, Column } from '@/lib/boards/types'
import { hm } from '@/lib/format'
import { Dialog, Select } from '@/components/ui'
import { Chart } from '@/components/charts'
import { useBoard } from './context'
import { bucket } from '@/lib/boards/dates'
import { itemsLabel, NothingHere, type ViewProps } from './view-bits'

const TYPES: { value: ChartSettings['type']; label: string }[] = [{ value: 'bar', label: 'Columns' }, { value: 'hbar', label: 'Bars' }, { value: 'stacked_bar', label: 'Stacked columns' }, { value: 'line', label: 'Line' }, { value: 'area', label: 'Area' }, { value: 'pie', label: 'Pie' }, { value: 'donut', label: 'Donut' }]
const AGG = [['sum', 'Sum'], ['avg', 'Average'], ['min', 'Smallest'], ['max', 'Largest'], ['count', 'Count of filled']].map(([value, label]) => ({ value: value!, label: label! }))
const plottable = (c: Column) => GROUPABLE.has(c.type) || isDateLike(c), measure = (c: Column) => isNumeric(c) || ['formula', 'time_tracking', 'mirror', 'rollup', 'rating', 'progress', 'vote'].includes(c.type)
export const chartOf = (s: ChartSettings | undefined, columns: Column[]): ChartSettings => s ?? { type: 'bar', x: columns.find((c) => c.type === 'status')?.key ?? columns.find(plottable)?.key ?? 'group_id', agg: 'count' }
export function ChartTools({ v }: Pick<ViewProps, 'v'>) {
  const { columns } = useBoard(), s = chartOf(v.s.chart, columns), set = (p: Partial<ChartSettings>) => v.keep({ chart: { ...s, ...p } }), xs = [{ value: 'group_id', label: 'Group' }, ...columns.filter(plottable).map((c) => ({ value: c.key, label: c.name }))], round = s.type === 'pie' || s.type === 'donut', x = columns.find((c) => c.key === s.x), y = columns.find((c) => c.key === s.y), F = 'flex items-center gap-1.5 text-sm text-ink-2', S = 'h-7.5 w-36 text-sm'
  return <><label className={F}>Show<Select aria-label="Chart type" className={S} value={s.type} options={TYPES} onChange={(t) => set({ type: t as ChartSettings['type'], ...(t === 'stacked_bar' && !s.stack ? { stack: xs.find((o) => o.value !== s.x)?.value } : {}) })} /></label><label className={F}>of<Select aria-label="Measure" className={S} value={s.y ?? ''} options={[{ value: '', label: 'Number of items' }, ...columns.filter(measure).map((c) => ({ value: c.key, label: c.name }))]} onChange={(k) => set({ y: k || undefined, agg: k ? (s.agg === 'count' ? 'sum' : s.agg) : 'count' })} /></label>
    {y && <Select aria-label="Combine as" className={S} value={s.agg} options={AGG} onChange={(a) => set({ agg: a as ChartSettings['agg'] })} />}<label className={F}>by<Select aria-label="Category" className={S} value={s.x} options={xs} onChange={(k) => set({ x: k! })} /></label>{x && isDateLike(x) && <Select aria-label="Date grouping" className="h-7.5 w-28 text-sm" value={s.bucket ?? 'month'} options={['day', 'week', 'month', 'quarter'].map((b) => ({ value: b, label: b.charAt(0).toUpperCase() + b.slice(1) }))} onChange={(b) => set({ bucket: b as ChartSettings['bucket'] })} />}
    {!round && <label className={F}>split by<Select aria-label="Split by" className={S} value={s.stack ?? ''} options={[{ value: '', label: 'Nothing' }, ...xs.filter((o) => o.value !== s.x)]} onChange={(k) => set({ stack: k || undefined })} /></label>}</>
}
export function ChartView({ v, items }: ViewProps) {
  const { columns, names, groups, openItem, board } = useBoard(), s = chartOf(v.s.chart, columns), clean = useMemo((): ChartSettings => (s.type === 'pie' || s.type === 'donut' ? { ...s, stack: undefined } : s), [s]), d = useMemo(() => chartData(items, clean, columns, names, groups), [items, clean, columns, names, groups]), [drill, setDrill] = useState<{ key: string; label: string } | null>(null), x = columns.find((c) => c.key === s.x), y = columns.find((c) => c.key === s.y), byKey = new Map(d.rows.map((r) => [r._key as string, d.colors.get(r._key as string)]))
  const hits = drill ? items.filter((i) => (s.x === 'group_id' ? (i.group_id ?? NONE) === drill.key : !x ? false : isDateLike(x) ? (() => { const t = spanOf(i, x)?.start; return (t ? bucket(t, s.bucket ?? 'month').key : NONE) === drill.key })() : groupKeys(x, i).includes(drill.key))) : [], title = `${y ? `${AGG.find((a) => a.value === s.agg)?.label ?? ''} of ${y.name}` : 'Items'} by ${x?.name ?? 'group'}`
  if (!items.length) return <NothingHere v={v} />
  return <div className="h-full overflow-auto px-4 pb-8 sm:px-6"><section className="card flex h-full max-h-160 min-h-80 flex-col p-4"><h2 className="pb-3 text-base">{title}</h2>{d.rows.length ? <div className="min-h-0 flex-1"><Chart title={title} type={s.type} rows={d.rows} x="label" series={d.series} height="100%" format={y?.type === 'time_tracking' ? 'minutes' : 'number'} colorBy={(r) => (d.series.length === 1 ? byKey.get(String(r._key)) : undefined)} onSelect={(r) => r._key && setDrill({ key: String(r._key), label: String(r.label) })} /></div> : <p className="m-auto text-sm text-ink-2">These columns have no values to chart yet.</p>}</section>
    {drill && <Dialog open onOpenChange={() => setDrill(null)} title={drill.label} description={itemsLabel(hits.length, board.item_name)}><ul className="max-h-96 overflow-y-auto">{hits.slice(0, 300).map((i) => <li key={i.id}><button onClick={() => { setDrill(null); openItem(i.id) }} className="w-full truncate rounded-md px-2 py-1.5 text-left text-sm hover:bg-hover">{i.name}</button></li>)}</ul></Dialog>}</div>
}
