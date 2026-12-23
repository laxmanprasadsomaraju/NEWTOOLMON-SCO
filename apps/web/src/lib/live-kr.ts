'use client'
import { useQueries } from '@tanstack/react-query'
import { api, type Row } from './api'
import { total, type Query, type Result } from './widgets'
/** Where a key result reads its number from. `of` makes it a share: matching records out of all of them, in percent. */
export type KrSource = { metric?: string; query?: Query; of?: Query }
export const isLive = (k: Row) => { const s = k.source as KrSource | null; return !!(s?.metric || s?.query?.source) }
const head = (s: KrSource) => (s.metric ? 'metrics' : s.query!.source.startsWith('board:') ? 'board' : s.query!.source)
export function useLiveKrs(krs: Row[]): (k: Row) => number | null | undefined {
  const auto = krs.filter(isLive)
  const res = useQueries({ queries: auto.map((k) => { const s = k.source as KrSource; return { queryKey: [head(s), 'kr', k.id, JSON.stringify(s)], staleTime: 60_000, queryFn: async () => { if (s.metric) return total(await api.get<{ value: number }>(`/metrics/${encodeURIComponent(s.metric)}/value`)); const n = total(await api.post<Result>('/query', s.query)); if (!s.of) return n; const all = total(await api.post<Result>('/query', s.of)); return all ? (n / all) * 100 : 0 } } }) })
  const map = new Map(auto.map((k, i) => [k.id, res[i]?.data])); return (k) => map.get(k.id)
}
