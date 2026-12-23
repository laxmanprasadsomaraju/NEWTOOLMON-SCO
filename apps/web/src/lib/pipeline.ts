import type { Row } from './api'
export const probability = (deal: Row, stage?: Row) => { if (stage?.kind === 'won') return 100; if (stage?.kind === 'lost') return 0; return Number(deal.probability ?? stage?.probability ?? 0) }
/** Deal value in the organisation's currency. value_base is server-converted; plain value is the fallback for same-currency deals. */
export const baseValue = (d: Row) => Number(d.value_base ?? d.value ?? 0)
export function stageSummary(deals: Row[], stage: Row) { const own = deals.filter((d) => d.stage_id === stage.id); return { deals: own, count: own.length, sum: own.reduce((s, d) => s + baseValue(d), 0), weighted: own.reduce((s, d) => s + (baseValue(d) * probability(d, stage)) / 100, 0) } }
/** Position between two neighbours; float positions mean one write per move. */
export function between(before?: number | null, after?: number | null) { if (before == null && after == null) return 1; if (before == null) return after! - 1; if (after == null) return before + 1; return (before + after) / 2 }
export type ForecastRow = { month: string; open: number; weighted: number; won: number; deals: Row[] }
/** Open deals by expected close month plus deals already won in their closing month. Undated open deals go last. */
export function forecast(deals: Row[], stages: Row[]): ForecastRow[] {
  const by = new Map(stages.map((s) => [s.id, s])); const out = new Map<string, ForecastRow>()
  for (const d of deals) {
    const st = by.get(d.stage_id); if (st?.kind === 'lost') continue
    const won = st?.kind === 'won', when: string | null = won ? d.closed_at ?? d.expected_close : d.expected_close, month = when ? when.slice(0, 7) : ''
    const r = out.get(month) ?? { month, open: 0, weighted: 0, won: 0, deals: [] }; const v = baseValue(d)
    if (won) r.won += v; else { r.open += v; r.weighted += (v * probability(d, st)) / 100 } r.deals.push(d); out.set(month, r)
  }
  return [...out.values()].sort((a, b) => (a.month || '9999').localeCompare(b.month || '9999'))
}
