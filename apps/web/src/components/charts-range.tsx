'use client'
/** Looking closer at a long stretch of time: a strip with the whole of it, and a window that can be dragged, or moved with the arrow keys. */
import { ZoomOut } from 'lucide-react'
import { useState, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react'
import { cn } from '@/lib/format'
import { thin } from '@/lib/look'
import { useSize, type Datum, type Series } from './charts'

/** From this many periods on a chart gets the strip. */
export const LONG = 40
type Part = 'from' | 'to' | 'move'
export function Ranged({ rows, series, x, children }: { rows: Datum[]; series: Series[]; x: string; children: (rows: Datum[]) => ReactNode }) {
  const n = rows.length, [span, setSpan] = useState<[number, number] | null>(null), [ref, { w }] = useSize(), [box, { h }] = useSize(), [drag, setDrag] = useState<{ part: Part; at: number; from: [number, number] } | null>(null)
  const least = Math.min(5, n) - 1, now: [number, number] = span && span[1] < n ? span : [0, n - 1], [a, z] = now, all = a === 0 && z === n - 1, name = (i: number) => String(rows[i]?.[x] ?? '')
  const put = (p: Part, by: number, [f, t]: [number, number] = now) => { const c = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v)), r: [number, number] = p === 'from' ? [c(f + by, 0, t - least), t] : p === 'to' ? [f, c(t + by, f + least, n - 1)] : [c(f + by, 0, n - 1 - (t - f)), c(t + by, t - f, n - 1)]; setSpan(r[0] === 0 && r[1] === n - 1 ? null : r) }
  const each = w / Math.max(1, n - 1), X = (i: number) => i * each, sum = rows.map((r) => series.filter((s) => !s.faint).reduce((k, s) => k + Number(r[s.key] ?? 0), 0)), hi = Math.max(0, ...sum), lo = Math.min(0, ...sum), Y = (v: number) => 30 - ((v - lo) / (hi - lo || 1)) * 26, line = thin(n, [sum], 200).map((i, k) => `${k ? 'L' : 'M'}${X(i).toFixed(1)} ${Y(sum[i]!).toFixed(1)}`).join('')
  const down = (part: Part) => (e: PointerEvent<HTMLElement>) => { e.preventDefault(); e.currentTarget.focus(); e.currentTarget.setPointerCapture(e.pointerId); setDrag({ part, at: e.clientX, from: now }) }, over = (e: PointerEvent) => { if (drag && each) put(drag.part, Math.round((e.clientX - drag.at) / each), drag.from) }, up = () => setDrag(null)
  const keys = (part: Part) => (e: KeyboardEvent) => { const big = Math.max(1, Math.round((z - a) / (part === 'move' ? 1 : 4))), by = { ArrowLeft: e.shiftKey ? -big : -1, ArrowDown: e.shiftKey ? -big : -1, ArrowRight: e.shiftKey ? big : 1, ArrowUp: e.shiftKey ? big : 1, PageDown: -big, PageUp: big, Home: -n, End: n }[e.key]; if (by === undefined) return; e.preventDefault(); e.stopPropagation(); put(part, by) }
  const grip = (part: Part, i: number, label: string) => ({ role: 'slider', tabIndex: 0, 'aria-label': label, 'aria-valuemin': 0, 'aria-valuemax': n - 1, 'aria-valuenow': i, 'aria-valuetext': part === 'move' ? `${name(a)} to ${name(z)}` : name(i), onKeyDown: keys(part), onPointerDown: down(part), onPointerMove: over, onPointerUp: up, onPointerCancel: up })
  return <div ref={box} className="flex h-full min-h-0 flex-col"><div className="min-h-0 flex-1">{children(all ? rows : rows.slice(a, z + 1))}</div>
    {(h === 0 || h >= 190) && <div className="shrink-0 pt-1.5"><div data-range className="flex h-5 items-center gap-2 text-2xs text-ink-3"><span className="min-w-0 truncate">{all ? `${name(0)} to ${name(n - 1)}. Drag the ends to look closer.` : `${name(a)} to ${name(z)}`}</span>{!all && <button type="button" data-action="charts.range.all" onClick={() => setSpan(null)} className="ml-auto flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-ink hover:bg-hover"><ZoomOut aria-hidden className="size-3" />Show all</button>}</div>
      <div ref={ref} className="relative mx-2 h-8 rounded bg-sunken select-none"><svg aria-hidden width="100%" height="32" className="absolute inset-0 block overflow-visible">{w > 0 && <path d={line} fill="none" stroke="var(--ink-3)" strokeWidth="1" />}<rect x="0" width={X(a)} height="32" fill="var(--surface)" opacity="0.65" /><rect x={X(z)} width={Math.max(0, w - X(z))} height="32" fill="var(--surface)" opacity="0.65" /></svg>
        <div data-action="charts.range.move" {...grip('move', a, 'The stretch that is shown')} className={cn('absolute inset-y-0 touch-none rounded-sm border-y border-line-strong focus-visible:outline-2 focus-visible:outline-accent', all ? 'cursor-default' : 'cursor-grab bg-accent/8 active:cursor-grabbing')} style={{ left: X(a), width: Math.max(4, X(z) - X(a)) }} />
        <div data-action="charts.range.from" {...grip('from', a, 'First period shown')} className={GRIP} style={{ left: X(a) - 10 }}><Bar /></div><div data-action="charts.range.to" {...grip('to', z, 'Last period shown')} className={GRIP} style={{ left: X(z) - 10 }}><Bar /></div></div></div>}</div>
}
const GRIP = 'group/grip absolute inset-y-0 flex w-5 cursor-ew-resize touch-none items-center justify-center rounded focus-visible:outline-2 focus-visible:outline-accent'
const Bar = () => <span aria-hidden className="h-5 w-1.5 rounded-full border border-surface bg-ink-2 group-hover/grip:bg-ink" />
