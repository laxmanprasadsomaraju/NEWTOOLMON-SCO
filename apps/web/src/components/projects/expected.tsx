'use client'
import { useQuery } from '@tanstack/react-query'
import { Info } from 'lucide-react'
import { useState } from 'react'
import { api } from '@/lib/api'
import type { Drill, Step } from '@/lib/drill'
import { cn, money, num, pct } from '@/lib/format'
import { ErrorState } from '@/components/ui'
import { Rows, Section } from '@/components/business'
import { DrillDrawer } from '@/components/reports/drill'

type Part = { label: string; value: unknown; format: string; minus?: boolean }
type Figure = Part & { key: string; formula: string; parts: Part[]; drill: { report: string; column: string; project_id: string; path: Step[] } | null }
type Expected = { currency: string | null; budget_hours: string | null; figures: Figure[]; tentative: { hours: string; cost?: string; revenue?: string } | null; notes: string[] }

/** What the project is heading for. Every figure says how it is made and opens to the records behind it. */
export function Expected({ id }: { id: string }) {
  const q = useQuery({ queryKey: ['projects', 'expected', id], queryFn: () => api.get<Expected>(`/projects/${id}/expected`) }), v = q.data; const [open, setOpen] = useState<Drill | null>(null)
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!v) return <Rows n={4} />
  const say = (x: Part) => (x.value === null || x.value === undefined ? '–' : x.format === 'money' ? money(x.value, v.currency ?? undefined) : x.format === 'percent' ? pct(Number(x.value)) : `${num(Number(x.value), 1)} h`), low = (f: Figure) => f.key.startsWith('margin') && Number(f.value) < 0
  return <Section title="Expected at completion"><ul className="card divide-y divide-line text-sm">{v.figures.map((f) => <li key={f.key} data-item={f.key} className="grid gap-x-6 gap-y-1 px-4 py-2.5 sm:grid-cols-[180px_130px_minmax(0,1fr)]">
      <span className={cn(f.key === 'margin_end' && 'font-semibold')}>{f.label}</span>
      <span className={cn('tabular-nums sm:text-right', f.key === 'margin_end' && 'font-semibold', low(f) && 'text-danger')}>{f.drill && f.value !== null ? <button type="button" data-action="projects.expected.open" title="See the records" className="underline decoration-line underline-offset-4 hover:decoration-ink" onClick={() => setOpen({ ask: { report: f.drill!.report, column: f.drill!.column, project_id: f.drill!.project_id }, title: f.label, path: f.drill!.path })}>{say(f)}</button> : say(f)}</span>
      <span className="min-w-0 text-ink-2">{f.formula}{f.parts.length > 0 && <span className="block text-xs text-ink-3 tabular-nums">{f.parts.map((p, i) => `${i ? (p.minus ? ' − ' : ' + ') : ''}${p.label.toLowerCase()} ${say(p)}`).join('')}{f.key === 'hours_end' && Number(v.budget_hours) > 0 ? `, of ${num(Number(v.budget_hours), 0)} h budgeted` : ''}</span>}</span>
    </li>)}</ul>
    {v.tentative && <p className="mt-2 text-sm text-ink-2">Not counted: {num(Number(v.tentative.hours), 1)} h of tentative bookings{v.tentative.cost !== undefined && `, which would cost ${money(v.tentative.cost, v.currency ?? undefined)}${Number(v.tentative.revenue) > 0 ? ` and bring in ${money(v.tentative.revenue, v.currency ?? undefined)}` : ''}`}.</p>}
    {v.notes.map((n) => <p key={n} className="mt-2 flex gap-2 text-sm text-ink-2"><Info aria-hidden className="mt-0.5 size-4 shrink-0 text-ink-3" />{n}</p>)}
    <DrillDrawer start={open} onClose={() => setOpen(null)} /></Section>
}
