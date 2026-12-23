'use client'
/** One chart component for reports, dashboards and board charts. Palette order is CVD-validated in both themes; never cycle it. */
import { Area, AreaChart, Bar, BarChart, CartesianGrid, Cell, LabelList, Legend, Line, LineChart, Pie, PieChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts'
import { useTheme } from 'next-themes'
import { useMe } from '@/lib/data'
import { compactMoney, hm, money, num, pct } from '@/lib/format'

const LIGHT = ['#008a66', '#d9691e', '#2f7de1', '#b98900', '#8a4fd0', '#d13f7f'], DARK = ['#2fa583', '#d9732f', '#4a8fe8', '#b88a14', '#9a6ae0', '#d9558c'], OTHER = '#8b8d98'
export const useSeries = () => (useTheme().resolvedTheme === 'dark' ? DARK : LIGHT)
export type Fmt = 'number' | 'money' | 'percent' | 'hours' | 'minutes' | 'text' | 'date'
export function useFormat() { const c = useMe().data?.org.base_currency ?? 'USD'; return (v: unknown, f?: string, short = false): string => v === null || v === undefined ? '–' : f === 'money' ? (short ? compactMoney(v, c) : money(v, c)) : f === 'percent' ? pct(v) : f === 'hours' ? `${num(v, 1)} h` : f === 'minutes' ? hm(v) : typeof v === 'number' ? num(v) : String(v) }
export type ChartType = 'bar' | 'hbar' | 'stacked_bar' | 'line' | 'area' | 'pie' | 'donut' | 'funnel'
export type Datum = Record<string, unknown>
type Props = { type: ChartType; rows: Datum[]; x: string; series: { key: string; label: string; color?: string }[]; format?: string; height?: number | `${number}%`; onSelect?: (row: Datum) => void; colorBy?: (row: Datum) => string | undefined; title: string }
const axis = { tick: { fill: 'var(--ink-2)', fontSize: 11 }, tickLine: false, axisLine: false } as const
export function Chart({ type, rows, x, series, format, height = 260, onSelect, colorBy, title }: Props) {
  const pal = useSeries(); const fmt = useFormat(); const color = (i: number, own?: string) => own ?? pal[i] ?? OTHER; const small = (v: unknown) => fmt(v, format, true)
  const tip = <Tooltip cursor={{ fill: 'var(--hover)', stroke: 'var(--line-strong)' }} contentStyle={{ background: 'var(--raised)', border: '1px solid var(--line)', borderRadius: 8, fontSize: 12, boxShadow: 'var(--shadow-2)' }} itemStyle={{ color: 'var(--ink)' }} labelStyle={{ color: 'var(--ink-2)' }} formatter={(v, n) => [fmt(v, format), n]} />
  const legend = series.length > 1 && <Legend iconType="square" iconSize={9} wrapperStyle={{ fontSize: 12 }} formatter={(v) => <span style={{ color: 'var(--ink-2)' }}>{v}</span>} />
  const click = onSelect && ((d: { payload?: Datum }) => d.payload && onSelect(d.payload)); const grid = <CartesianGrid vertical={false} stroke="var(--line)" />
  // Counts never have halves, so their axis shouldn't either.
  const whole = rows.every((r) => series.every((s) => Number.isInteger(Number(r[s.key] ?? 0))))
  let body
  if (type === 'pie' || type === 'donut') {
    // Past six slices colours stop being tellable apart, so the tail folds into "Other".
    const k = series[0]!.key, sorted = [...rows].filter((r) => Number(r[k]) > 0).sort((a, b) => Number(b[k]) - Number(a[k])); const data = sorted.length > 6 ? [...sorted.slice(0, 5), { [x]: 'Other', [k]: sorted.slice(5).reduce((s, r) => s + Number(r[k]), 0), _other: true }] : sorted
    body = <PieChart>{tip}<Legend iconType="square" iconSize={9} layout="vertical" align="right" verticalAlign="middle" wrapperStyle={{ fontSize: 12, maxWidth: '45%' }} formatter={(v) => <span style={{ color: 'var(--ink-2)' }}>{v}</span>} /><Pie data={data} dataKey={k} nameKey={x} innerRadius={type === 'donut' ? '58%' : 0} outerRadius="88%" stroke="var(--surface)" strokeWidth={2} isAnimationActive={false} onClick={click}>{data.map((r, i) => <Cell key={i} fill={'_other' in r ? OTHER : color(i, colorBy?.(r))} />)}</Pie></PieChart>
  } else if (type === 'line') body = <LineChart data={rows} margin={{ top: 8, right: 12, left: 0 }}>{grid}<XAxis dataKey={x} {...axis} minTickGap={24} /><YAxis allowDecimals={!whole} {...axis} width={52} tickFormatter={small} />{tip}{legend}{series.map((s, i) => <Line key={s.key} dataKey={s.key} name={s.label} stroke={color(i, s.color)} strokeWidth={2} dot={rows.length < 3 ? { r: 4 } : false} activeDot={{ r: 4.5, stroke: 'var(--surface)', strokeWidth: 2 }} connectNulls isAnimationActive={false} />)}</LineChart>
  else if (type === 'area') body = <AreaChart data={rows} margin={{ top: 8, right: 12, left: 0 }}>{grid}<XAxis dataKey={x} {...axis} minTickGap={24} /><YAxis allowDecimals={!whole} {...axis} width={52} tickFormatter={small} />{tip}{legend}{series.map((s, i) => <Area key={s.key} dataKey={s.key} name={s.label} stackId={series.length > 1 ? 'a' : undefined} stroke={color(i, s.color)} strokeWidth={2} fill={color(i, s.color)} fillOpacity={0.16} isAnimationActive={false} />)}</AreaChart>
  else { const side = type === 'hbar' || type === 'funnel', stack = type === 'stacked_bar'
    body = <BarChart data={rows} layout={side ? 'vertical' : 'horizontal'} margin={{ top: 8, right: side ? 56 : 12, left: 0 }} barGap={2}>{side ? <CartesianGrid horizontal={false} stroke="var(--line)" /> : grid}{side ? <><XAxis type="number" allowDecimals={!whole} {...axis} tickFormatter={small} /><YAxis type="category" dataKey={x} {...axis} width={120} /></> : <><XAxis dataKey={x} {...axis} minTickGap={8} /><YAxis allowDecimals={!whole} {...axis} width={52} tickFormatter={small} /></>}{tip}{legend}{series.map((s, i) => <Bar key={s.key} dataKey={s.key} name={s.label} stackId={stack ? 'a' : undefined} fill={color(i, s.color)} maxBarSize={28} radius={stack ? 0 : side ? [0, 4, 4, 0] : [4, 4, 0, 0]} stroke={stack ? 'var(--surface)' : undefined} strokeWidth={stack ? 1 : 0} isAnimationActive={false} onClick={click} cursor={onSelect ? 'pointer' : undefined}>{series.length === 1 && colorBy && rows.map((r, j) => <Cell key={j} fill={colorBy(r) ?? color(0)} />)}{side && series.length === 1 && <LabelList dataKey={s.key} position="right" formatter={(v) => small(v)} style={{ fill: 'var(--ink-2)', fontSize: 11 }} />}</Bar>)}</BarChart> }
  return <figure aria-label={title} className="h-full w-full"><div style={{ height }}><ResponsiveContainer width="100%" height="100%">{body}</ResponsiveContainer></div>
    <div className="sr-only"><table><caption>{title}</caption><thead><tr><th>{x}</th>{series.map((s) => <th key={s.key}>{s.label}</th>)}</tr></thead><tbody>{rows.map((r, i) => <tr key={i}><td>{String(r[x] ?? '')}</td>{series.map((s) => <td key={s.key}>{fmt(r[s.key], format)}</td>)}</tr>)}</tbody></table></div></figure>
}
