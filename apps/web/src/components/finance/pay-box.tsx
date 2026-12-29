'use client'
import { Check, Copy } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { money } from '@/lib/format'
import { Button } from '@/components/ui'
import type { Pay } from './document-paper'

/** What a client needs to pay, without typing any of it off the paper. */
export function PayBox({ pay }: { pay: Pay }) {
  const [copied, setCopied] = useState(''), copy = (label: string, value: string) => navigator.clipboard.writeText(value).then(() => { setCopied(label); setTimeout(() => setCopied(''), 1500) }, () => toast.error('This browser doesn’t allow copying'))
  const rows: [string, string, string][] = [['Account', pay.iban, pay.iban.replace(/\s/g, '')], ...(pay.bic ? [['BIC', pay.bic, pay.bic] as [string, string, string]] : []), ['Name', pay.to, pay.to], ['Reference', pay.about, pay.about]]
  return <section aria-label="Pay this invoice" className="no-print card mx-auto mb-6 flex max-w-[820px] flex-wrap items-center gap-x-8 gap-y-4 p-5">
    <div className="min-w-64 flex-1"><h2 className="text-base">{money(pay.amount, pay.currency)} to pay</h2>
      <dl className="mt-3 grid gap-1 text-sm">{rows.map(([k, shown, value]) => <div key={k} data-item={k} className="flex min-h-8 items-center gap-3"><dt className="w-20 shrink-0 text-ink-3">{k}</dt><dd className="min-w-0 flex-1 break-words tabular-nums">{shown}</dd><Button data-action="finance.pay-box.copy" variant="ghost" size="sm" icon={copied === k ? Check : Copy} aria-label={`Copy ${k.toLowerCase()}`} onClick={() => copy(k, value)}>{copied === k ? 'Copied' : 'Copy'}</Button></div>)}</dl></div>
    {pay.code && <figure className="w-36 text-center"><img src={`data:image/png;base64,${pay.code}`} alt="Code with the payment filled in, for a banking app" className="w-full rounded-md bg-white" />{/* eslint-disable-line @next/next/no-img-element */}<figcaption className="mt-1.5 text-xs text-ink-3">Scan with your banking app</figcaption></figure>}
  </section>
}
