'use client'
import { ChevronRight } from 'lucide-react'
import { Fragment, useState } from 'react'
import type { Row } from '@/lib/api'
import { cn, date, money } from '@/lib/format'
import { baseValue, forecast, probability } from '@/lib/pipeline'
import { Chart } from '@/components/charts'
import { Empty } from '@/components/ui'
import { Stats, useBase } from '@/components/business'
/** Expected close by month: what is won, and what open deals are worth after probability. */
export function DealForecast({ deals, stages, onOpen }: { deals: Row[]; stages: Row[]; onOpen: (id: string) => void }) {
  const base = useBase(); const [open, setOpen] = useState<string | null>(null); const year = new Date().getFullYear(); const rows = forecast(deals, stages).filter((r) => !r.month || r.open || Number(r.month.slice(0, 4)) >= year)
  if (!rows.length) return <Empty title="Nothing to forecast yet" body="Give open deals a value and an expected close date." />
  const label = (m: string) => (m ? date(`${m}-01`, 'MMM yyyy') : 'No close date'); const t = rows.reduce((a, r) => ({ open: a.open + r.open, weighted: a.weighted + r.weighted, won: a.won + r.won }), { open: 0, weighted: 0, won: 0 }); const m = (v: number) => money(v, base, { maximumFractionDigits: 0 }); const dated = rows.filter((r) => r.month)
  return <div className="grid gap-5"><Stats items={[{ label: `Won since January ${year}`, value: m(t.won) }, { label: 'Open pipeline', value: m(t.open) }, { label: 'Weighted', value: m(t.weighted), note: 'Value × probability' }, { label: 'Won + weighted', value: m(t.won + t.weighted) }]} />
    {!!dated.length && <div className="card p-4"><Chart title="Won and weighted open value by month" type="stacked_bar" format="money" x="label" rows={dated.map((r) => ({ label: label(r.month), won: r.won, weighted: Math.round(r.weighted) }))} series={[{ key: 'won', label: 'Won' }, { key: 'weighted', label: 'Weighted open' }]} /></div>}
    <div className="card overflow-x-auto"><table className="w-full text-sm"><thead><tr className="h-9 border-b border-line text-xs text-ink-3"><th className="px-3 text-left font-medium">Close month</th>{['Deals', 'Open', 'Weighted', 'Won', 'Won + weighted'].map((h) => <th key={h} className="px-3 text-right font-medium whitespace-nowrap">{h}</th>)}</tr></thead><tbody>{rows.map((r) => <Fragment key={r.month}><tr className="h-10 border-b border-line"><td className="px-1.5"><button data-action="crm.forecast.press" aria-expanded={open === r.month} onClick={() => setOpen(open === r.month ? null : r.month)} className="flex h-8 items-center gap-1 rounded-md px-1.5 font-medium whitespace-nowrap hover:bg-hover"><ChevronRight className={cn('size-4 text-ink-3 transition-transform', open === r.month && 'rotate-90')} />{label(r.month)}</button></td><td className="px-3 text-right">{r.deals.length}</td><td className="px-3 text-right">{m(r.open)}</td><td className="px-3 text-right">{m(r.weighted)}</td><td className="px-3 text-right">{m(r.won)}</td><td className="px-3 text-right font-medium">{m(r.won + r.weighted)}</td></tr>
      {open === r.month && r.deals.map((d) => { const s = stages.find((x) => x.id === d.stage_id); return <tr key={d.id} data-item={d.id} className="h-9 border-b border-line bg-sunken/50 text-ink-2"><td className="px-3 pl-9"><button data-action="crm.forecast.open-name" className="max-w-72 truncate text-ink hover:underline" onClick={() => onOpen(d.id)}>{d.name}</button></td><td className="px-3 text-right text-xs whitespace-nowrap" colSpan={2}>{s?.name}</td><td className="px-3 text-right">{probability(d, s)}%</td><td className="px-3 text-right" colSpan={2}>{m(baseValue(d))}</td></tr> })}</Fragment>)}</tbody></table></div></div>
}
