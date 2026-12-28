'use client'
import { CircleHelp } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { cn, date, money, pct } from '@/lib/format'
import { ErrorState, IconButton, Popover, Skeleton } from '@/components/ui'
import { useWhy, type Ask, type Rule } from './use-prices'

/** The rule that counts, and in grey those it beat. Each leads to where it is set. */
function Rules({ rules, currency }: { rules: Rule[]; currency: string }) {
  return <ol className="grid gap-0.5">{rules.map((r, i) => { const text = <><span className="min-w-0 flex-1">{r.label}{(r.from || r.until) && <span className="block text-xs text-ink-3">{r.from ? `from ${date(r.from)}` : 'always'}{r.until && ` until ${date(r.until)}`}</span>}</span><span className="tabular-nums">{money(r.amount, currency)}</span></>, cls = cn('flex items-start gap-3 rounded px-1.5 py-1 text-sm', r.wins ? 'bg-sunken font-medium' : 'text-ink-3')
    return <li key={i} data-item={i}>{r.url ? <Link data-action="prices.why.rule" data-item={i} href={r.url} className={cn(cls, 'hover:bg-hover')}>{text}</Link> : <span className={cls}>{text}</span>}</li> })}</ol>
}
export function WhyBody({ ask }: { ask: Ask }) {
  const q = useWhy(ask, true), w = q.data; if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!w) return <Skeleton className="h-28" />; const kept = w.kept
  return <div className="grid gap-3 p-1.5" aria-live="polite">
    <p className="flex items-baseline gap-2"><span className="text-lg font-semibold tabular-nums">{money(w.price, w.currency)}</span><span className="text-sm text-ink-2">an hour{w.project_price && `, ${money(w.project_price.amount, w.project_price.currency)} on the invoice`}</span></p>
    {kept && !kept.same && <p className="rounded-md bg-warn-soft px-2 py-1.5 text-sm">This entry was kept with {money(kept.price, w.currency)}. Prices have changed since; what is logged stays as it was.</p>}
    {!w.rules.length ? <p className="text-sm text-ink-2">No price is set for this person, their role, their level or on a rate card.</p> : <div><p className="mb-1 px-1.5 text-xs text-ink-3">{w.rules.length > 1 ? 'The first one counts' : 'Set in one place only'}</p><Rules rules={w.rules} currency={w.currency} /></div>}
    {w.steps.length > 1 && <ul className="grid gap-1 border-t border-line pt-2 text-sm">{w.steps.slice(1).map((s) => <li key={s.label} className="flex gap-3 px-1.5"><span className="flex-1">{s.label}<span className="block text-xs text-ink-3">{s.sum}</span></span><span className="tabular-nums">{money(s.amount, w.currency)}</span></li>)}</ul>}
    {w.cost !== undefined && <div className="border-t border-line pt-2"><p className="mb-1 flex px-1.5 text-xs text-ink-3"><span className="flex-1">Cost</span>{w.margin_pct != null && <span>Margin {pct(w.margin_pct, 0)}</span>}</p>{w.cost_rules?.length ? <Rules rules={w.cost_rules} currency={w.currency} /> : <p className="px-1.5 text-sm text-ink-2">No cost is set, so the margin can’t be worked out.</p>}</div>}
  </div>
}
/** A small question mark that says why an hour is priced as it is. */
export function WhyPrice({ ask, item, label = 'Why this price?' }: { ask: Ask; item?: string; label?: string }) {
  const [open, setOpen] = useState(false)
  return <Popover open={open} onOpenChange={setOpen} align="end" className="w-88 max-w-[calc(100vw-1rem)]" trigger={<IconButton data-action="prices.why.open" data-item={item} label={label} icon={CircleHelp} className="size-6 text-ink-3" />}>{open && <WhyBody ask={ask} />}</Popover>
}
