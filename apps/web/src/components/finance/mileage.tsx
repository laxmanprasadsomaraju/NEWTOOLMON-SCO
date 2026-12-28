'use client'
import { useEffect } from 'react'
import type { Row } from '@/lib/api'
import { useList } from '@/lib/data'
import { cn, date, iso, money, num } from '@/lib/format'
import { Button, Dialog, FormField, Input, Select } from '@/components/ui'
import { RecordTable } from '@/components/records'

type Kind = 'receipt' | 'mileage' | 'allowance'
const unitOf = (u: string, n = 2) => u === 'day' ? (n === 1 ? 'day' : 'days') : u
/** Distance or days times a rate an admin entered. The engine works the amount out again; this only shows it early. */
export function Claim({ kind, setKind, v, set, error }: { kind: Kind; setKind: (k: Kind) => void; v: Row; set: (x: Record<string, unknown>) => void; error: (f: string) => string | undefined }) {
  const all = useList('expense_rates', { limit: 500 }), rows = all.data?.data ?? [], on = v.date || iso(new Date()), fits = rows.filter((r) => r.kind === kind && (!r.starts_on || r.starts_on <= on) && (!r.ends_on || r.ends_on >= on)), rate = fits.find((r) => r.id === v.rate_id), only = fits.length === 1 ? fits[0]!.id : null
  // One rate is no choice, and a rate that doesn't count on this day can't stay chosen.
  useEffect(() => { if (kind !== 'receipt' && all.data && !rate && (v.rate_id || only)) set({ rate_id: only }) }, [kind, only, rate, v.rate_id, all.data]) // eslint-disable-line react-hooks/exhaustive-deps
  if (!rows.length) return null
  const n = Number(v.quantity) || 0, has = (k: string) => rows.some((r) => r.kind === k)
  return <><div className="flex flex-wrap gap-1.5 sm:col-span-2" role="group" aria-label="Kind">{([['receipt', 'Receipt'], ['mileage', 'Drive'], ['allowance', 'Daily allowance']] as const).filter(([k]) => k === 'receipt' || has(k)).map(([k, l]) => <Button data-action="finance.mileage.kind" data-value={k} data-item={k} key={k} type="button" size="sm" aria-pressed={kind === k} variant={kind === k ? 'primary' : undefined} onClick={() => setKind(k)}>{l}</Button>)}</div>
    {kind !== 'receipt' && (!fits.length ? <p className="text-sm text-warn sm:col-span-2">No rate counts on {date(on)}. An admin can add one.</p> : <><FormField label={kind === 'mileage' ? `Distance${rate ? `, ${rate.unit}` : ''}` : 'Days'} required error={error('quantity')}>{(p) => <Input data-action="finance.mileage.quantity" {...p} inputMode="decimal" value={v.quantity ?? ''} onChange={(e) => set({ quantity: e.target.value.replace(',', '.') || null })} />}</FormField>
      <FormField label="Rate" required error={error('rate_id')}>{(p) => <Select data-action="finance.mileage.rate" {...p} value={v.rate_id} onChange={(x) => set({ rate_id: x })} options={fits.map((r) => ({ value: r.id, label: [r.name, r.country].filter(Boolean).join(', '), hint: `${money(r.rate, r.currency, { maximumFractionDigits: 4 })} per ${unitOf(r.unit, 1)}` }))} />}</FormField>
      <FormField className="sm:col-span-2" label={kind === 'mileage' ? 'From and to' : 'Where'} error={error('route')}>{(p) => <Input data-action="finance.mileage.route" {...p} placeholder={kind === 'mileage' ? 'Office to client and back' : ''} value={v.route ?? ''} onChange={(e) => set({ route: e.target.value || null })} />}</FormField>
      <p className={cn('text-sm sm:col-span-2', !(n && rate) && 'text-ink-3')} role="status">{n && rate ? <>{num(n)} {unitOf(rate.unit, n)} at {money(rate.rate, rate.currency, { maximumFractionDigits: 4 })} is <span className="font-semibold">{money(n * Number(rate.rate), rate.currency)}</span></> : 'The amount follows from the rate.'}</p></>)}</>
}
/** How the amount of a claim came about. */
export function RouteLine({ e }: { e: Row }) { return e.rate_id ? <p className="text-sm text-ink-2">{num(e.quantity)} × {money(e.unit_rate, e.currency, { maximumFractionDigits: 4 })}{e._labels?.rate_id && `, ${e._labels.rate_id}`}{e.route && ` · ${e.route}`}</p> : null }
export function RatesDialog({ onClose }: { onClose: () => void }) {
  return <Dialog data-action="finance.mileage.rates-dialog" open onOpenChange={(o) => !o && onClose()} size="xl" title="Mileage and daily rates" description="Keystead brings no figures of its own: enter the ones that count for you, per country if they differ. When a rate changes, give the old one a last day and add the new one."><RecordTable resource="expense_rates" formFields={['name', 'kind', 'rate', 'unit', 'currency', 'country', 'starts_on', 'ends_on', 'note']} columns={['name', 'kind', 'country', 'rate', 'unit', 'currency', 'starts_on', 'ends_on']} empty={{ title: 'No rates yet', body: 'Add one for driving, one for a full day away, or both.' }} /></Dialog>
}
