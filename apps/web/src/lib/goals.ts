import type { Row } from './api'
import type { Node } from './tree'
const clamp = (n: number) => Math.max(0, Math.min(1, n))
/** 0–1. Works for "reduce to" targets too, where the target is below the start. */
export function krProgress(kr: Record<string, any>, live?: number | null): number { // eslint-disable-line @typescript-eslint/no-explicit-any
  const now = Number(live ?? kr.current_value ?? 0), from = Number(kr.start_value ?? 0), to = Number(kr.target_value ?? 100)
  if (kr.kind === 'boolean') return now >= (to || 1) ? 1 : 0
  return to === from ? (now >= to ? 1 : 0) : clamp((now - from) / (to - from))
}
/** Weighted mean of a goal's own key results and its sub-goals (each sub-goal weighs 1). Null when there is nothing to measure. */
export function goalProgress(node: Node<Row>, krs: Map<string, Row[]>, live: (kr: Row) => number | null | undefined = () => undefined): number | null {
  if (node.row.status === 'done') return 1
  const own = (krs.get(node.row.id) ?? []).map((k): [number, number] => [krProgress(k, live(k)), Number(k.weight ?? 1)])
  const subs = node.children.flatMap((c): [number, number][] => { const p = goalProgress(c, krs, live); return p === null ? [] : [[p, 1]] })
  const parts = [...own, ...subs], weight = parts.reduce((s, [, w]) => s + w, 0)
  return weight > 0 ? parts.reduce((s, [p, w]) => s + p * w, 0) / weight : null
}
/** Share of the goal's time that has passed, to show whether progress keeps up with the calendar. */
export function elapsed(start?: string | null, due?: string | null, now = new Date()): number | null {
  if (!start || !due) return null; const a = Date.parse(start), b = Date.parse(due); return b > a ? clamp((now.getTime() - a) / (b - a)) : null
}
/** What the numbers suggest; the owner still decides the status. */
export const suggestStatus = (progress: number | null, time: number | null) => progress === null ? null : progress >= 1 ? 'done' : time === null ? null : progress >= time - 0.1 ? 'on_track' : progress >= time - 0.3 ? 'at_risk' : 'off_track'
