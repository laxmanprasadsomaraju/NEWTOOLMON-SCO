import { Fragment } from 'react'
import type { Quote } from '@/lib/agreements/types'
import { cn, money, num } from '@/lib/format'
export type QuoteWords = { item: string; qty: string; price: string; amount: string; total: string; subtotal: string; tax: string; optional: string }
/** The quote as it stands. Prices are never typed here: the quote is their only home. */
export function QuoteTable({ quote, words: l = { item: 'Item', qty: 'Qty', price: 'Price', amount: 'Amount', total: 'Total', subtotal: 'Subtotal', tax: 'Tax', optional: 'optional' } }: { quote: Quote; words?: QuoteWords }) {
  const d = quote, c = d.currency, lines = quote.lines.filter((x) => !x.optional || x.selected), tax = Number(d.tax_total ?? Number(d.total ?? 0) - Number(d.subtotal ?? 0))
  const sum = (label: string, v: unknown, strong?: boolean) => <tr key={label}><td colSpan={4} className={cn('border-0! text-end!', strong && 'font-semibold')}><span className={strong ? '' : 'text-ink-2'}>{label}</span> <span className="ms-3">{money(v, c)}</span></td></tr>
  return <div className="prose-ks my-3 overflow-x-auto"><table className="w-full text-sm"><thead><tr><th>{l.item}</th><th className="text-end!">{l.qty}</th><th className="text-end! max-sm:hidden">{l.price}</th><th className="text-end!">{l.amount}</th></tr></thead>
    <tbody>{lines.map((x, i) => <Fragment key={x.id ?? i}>{x.section && x.section !== lines[i - 1]?.section && <tr><td colSpan={4} className="font-semibold">{x.section}</td></tr>}<tr><td><span className="font-medium">{x.name}</span>{x.optional && <span className="text-ink-3"> · {l.optional}</span>}{x.description && <span className="block text-xs whitespace-pre-line text-ink-2">{x.description}</span>}</td><td className="text-end! whitespace-nowrap">{x.quantity != null ? num(x.quantity) : ''}{x.unit ? ` ${x.unit}` : ''}</td><td className="text-end! max-sm:hidden">{x.unit_price != null ? money(x.unit_price, c) : ''}</td><td className="text-end!">{x.amount != null ? money(x.amount, c) : ''}</td></tr></Fragment>)}</tbody>
    <tfoot>{tax !== 0 && [sum(l.subtotal, d.subtotal), sum(l.tax, tax)]}{sum(l.total, d.total, true)}</tfoot></table></div>
}
