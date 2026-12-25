'use client'
import { Info } from 'lucide-react'
import { useContext } from 'react'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import { WIDGETS, type DashFilters, type Query, type Settings, type WidgetType } from '@/lib/widgets'
import { Icon } from '@/components/icon'
import { Dialog, ErrorState, Skeleton } from '@/components/ui'
import { OnDashboard } from './data'
import { LiveWidget } from './tile'

export type Offered = { type: WidgetType; label: string; title: string; why: string; score: number; settings: Settings; w: number; h: number }
type Answer = { data: { records?: number; groups?: number; series?: number; periods?: number; empty_periods?: number; below_zero?: boolean } | null; charts: Offered[]; poor: { type: WidgetType; label: string; why: string }[]; none?: string }
const plural = (n: number, w: string) => `${n.toLocaleString()} ${w}${n === 1 ? '' : 's'}`
/** Keeps what was already chosen about the question and the look, and takes the rest from the suggestion. */
export const taken = (now: Settings, o: Offered): Settings => ({ ...now, metric: undefined, metric_group: undefined, second: undefined, third: undefined, source: undefined, report: undefined, ...o.settings, look: now.look || o.settings.look ? { ...now.look, ...o.settings.look, columns: undefined } : undefined })

/** Charts that suit the data, best first, each with its reason and the real figures. */
export function Suggestions({ query, source, filters, now, onPick, onType }: { query?: Query; source?: string; filters: DashFilters; now?: WidgetType; onPick: (o: Offered) => void; /** Takes a kind that fits less well anyway. */ onType?: (t: WidgetType) => void }) {
  const { controls } = useContext(OnDashboard), body = { ...(query?.group_by?.length ? { query } : { source: query?.source ?? source }), filters, controls, limit: 8 }, q = useQuery({ queryKey: ['reports', 'suggest', body], queryFn: () => api.post<Answer>('/charts/suggest', body), placeholderData: keepPreviousData, staleTime: 60_000 }), a = q.data
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />
  if (!a) return <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">{Array.from({ length: 6 }, (_, i) => <Skeleton key={i} className="h-56" />)}</div>
  const d = a.data, facts = d ? [d.records !== undefined && plural(d.records, 'record'), !!d.groups && plural(d.groups, 'group'), !!d.series && `${d.series} parts`, !!d.periods && plural(d.periods, 'period'), !!d.empty_periods && `${d.empty_periods} of them empty`, d.below_zero && 'some figures below zero'].filter(Boolean).join(', ') : ''
  return <div className="grid gap-5" data-region="charts.suggest">{facts && <p className="text-sm text-ink-2">Looked at {facts}.</p>}{!a.charts.length ? <p className="py-8 text-center text-sm text-ink-2">{a.none ?? 'There is nothing to draw yet.'}</p> : <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">{a.charts.map((c, i) => <li key={`${c.type}${i}`} data-item={`${c.type}${i}`} className="relative flex min-w-0 flex-col rounded-lg border border-line p-3 focus-within:border-accent hover:border-line-strong"><p className="flex items-center gap-1.5 text-sm font-medium"><Icon name={WIDGETS[c.type]?.icon ?? 'chart-column'} className="size-4 shrink-0 text-ink-3" /><span className="min-w-0 truncate">{c.title || c.label}</span></p><p className="text-xs text-ink-3">{c.label}{now === c.type && ', shown now'}</p><div aria-hidden inert className="pointer-events-none my-2 h-36 overflow-hidden"><LiveWidget plain widget={{ type: c.type, title: c.title || c.label, settings: c.settings }} filters={filters} /></div><p className="text-xs text-ink-2">{c.why}</p><button type="button" data-action="charts.suggest.pick" data-item={c.type} onClick={() => onPick(c)} aria-label={`Use this: ${c.title || c.label}, ${c.label}`} className="absolute inset-0 rounded-lg focus-visible:outline-2" /></li>)}</ul>}
    {a.poor.length > 0 && <details className="text-sm"><summary data-action="charts.suggest.poor" className="flex cursor-pointer items-center gap-1.5 text-ink-2"><Info className="size-4 text-ink-3" />{plural(a.poor.length, 'kind')} that {a.poor.length === 1 ? 'fits' : 'fit'} less well, and why</summary><ul className="mt-2 grid gap-1.5 sm:grid-cols-2">{a.poor.map((p) => <li key={p.type} data-item={p.type} className="flex gap-2 rounded-md border border-line p-2"><Icon name={WIDGETS[p.type]?.icon ?? 'chart-column'} className="mt-0.5 size-4 shrink-0 text-ink-3" /><div className="min-w-0 flex-1"><p className="font-medium">{p.label}</p><p className="text-xs text-ink-2">{p.why}</p></div>{onType && <button type="button" data-action="charts.suggest.anyway" data-item={p.type} onClick={() => onType(p.type)} className="self-start text-xs underline-offset-2 hover:underline">Use it anyway</button>}</li>)}</ul></details>}</div>
}
export const SuggestDialog = ({ onClose, ...p }: Parameters<typeof Suggestions>[0] & { onClose: () => void }) => <Dialog data-action="charts.suggest.dialog" open onOpenChange={onClose} size="xl" title="Charts that suit this data" description="Worked out from your data by fixed rules. Pick one to use it; everything can still be changed."><Suggestions {...p} /></Dialog>
