'use client'
import { ArrowUpDown, ChartPie, CircleAlert, ListTree, MoveUpRight, Waypoints, type LucideIcon } from 'lucide-react'
import { useContext, useState } from 'react'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import type { Ask, Drill, Step } from '@/lib/drill'
import { missing, WIDGETS, type DashFilters } from '@/lib/widgets'
import { DrillDrawer } from '@/components/reports/drill'
import { Button, Drawer, ErrorState, Skeleton } from '@/components/ui'
import { OnDashboard, type Draft } from './data'

type Found = { kind: 'trend' | 'unusual' | 'latest' | 'concentration' | 'spread' | 'before'; text: string; path: Step[] }
type Answer = { findings: Found[]; enough: boolean; why?: string | null; about?: string | null; records?: number; ask?: Ask; column?: string; caution?: string }
const KIND: Record<Found['kind'], [LucideIcon, string]> = { trend: [MoveUpRight, 'Direction'], unusual: [CircleAlert, 'Out of the ordinary'], latest: [ArrowUpDown, 'Latest period'], concentration: [ChartPie, 'Weight'], spread: [Waypoints, 'Spread'], before: [ArrowUpDown, 'Against the period before'] }
export const canFind = (w: Draft) => ['measure', 'report'].includes(WIDGETS[w.type]?.shape) && !missing(w.type, w.settings)
/** What stands out in a figure or chart, with the way to the records. */
export function Findings({ widget: w, filters }: { widget: Draft; filters: DashFilters }) {
  const { controls } = useContext(OnDashboard), { look: _l, ...settings } = w.settings, body = { type: w.type, settings, filters, controls }, q = useQuery({ queryKey: ['reports', 'findings', body], enabled: canFind(w), queryFn: () => api.post<Answer>('/charts/findings', body), placeholderData: keepPreviousData, staleTime: 60_000 }), [open, setOpen] = useState<Drill | null>(null), a = q.data
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!a) return <div className="grid gap-2"><Skeleton className="h-14" /><Skeleton className="h-14" /></div>
  return <div data-region="charts.findings">{!a.findings.length ? <p className="text-sm text-ink-2">{a.why ?? 'Nothing stands out.'}</p> : <><ul className="grid gap-2">{a.findings.map((f, i) => { const [I, name] = KIND[f.kind] ?? [CircleAlert, '']; return <li key={i} data-item={f.kind} className="flex gap-3 rounded-lg border border-line p-3"><I aria-hidden className="mt-0.5 size-4 shrink-0 text-ink-3" /><div className="min-w-0 flex-1"><p className="text-xs text-ink-3">{name}</p><p className="text-sm">{f.text}</p></div>{a.ask && <Button data-action="charts.findings.records" data-item={i} size="xs" variant="ghost" icon={ListTree} onClick={() => setOpen({ ask: { ...a.ask, ...(a.column && { column: a.column }) } as Ask, title: w.title || WIDGETS[w.type].label, path: f.path })}>See the records</Button>}</li> })}</ul><p className="mt-2 text-xs text-ink-3">{a.caution}</p></>}{open && <DrillDrawer start={open} onClose={() => setOpen(null)} />}</div>
}
export const FindingsDrawer = ({ onClose, ...p }: Parameters<typeof Findings>[0] & { onClose: () => void }) => <Drawer data-action="charts.findings.drawer" open onOpenChange={onClose} title={`What stands out: ${p.widget.title || WIDGETS[p.widget.type].label}`}><div className="p-5"><Findings {...p} /></div></Drawer>
