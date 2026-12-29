'use client'
import { ImageUp, Trash2 } from 'lucide-react'
import { useRef, useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError, type Row } from '@/lib/api'
import { useAction, useMe, type Me } from '@/lib/data'
import { iso } from '@/lib/format'
import { ColorButton } from '@/components/color-pick'
import { DocumentPaper } from '@/components/finance/document-paper'
import { Button, FormField, Input, Skeleton, Textarea } from '@/components/ui'
import { Panel } from './parts'

const LINES = [['street', 'Street'], ['postal_code', 'Postal code'], ['city', 'City'], ['region', 'State or region'], ['country', 'Country']] as const
/** What electronic invoices need beside the address and the tax number. */
const MORE = [['reg_number', 'Registration number', 'In the company register'], ['email', 'Email for questions about invoices', undefined], ['phone', 'Phone for questions about invoices', undefined], ['e_address', 'Electronic address', 'Such as 0208:0123456789. Empty: worked out from your tax number']] as const
type Details = { logo?: string | null; color?: string | null; vat_number?: string; reg_number?: string; email?: string; phone?: string; e_address?: string; bank_details?: string; address?: Record<string, string> }
const LIMIT = 88_000
/** A logo as a small picture of its own, so papers never have to fetch it. Tries smaller sizes until it fits. */
async function shrink(f: File): Promise<string> {
  const url = URL.createObjectURL(f)
  try {
    const img = new Image(); img.src = url; await img.decode(); const w = img.naturalWidth || 600, h = img.naturalHeight || 200
    for (const max of [720, 480, 320, 200, 120]) {
      const k = Math.min(1, max / Math.max(w, h)), c = document.createElement('canvas'); c.width = Math.max(1, Math.round(w * k)); c.height = Math.max(1, Math.round(h * k)); c.getContext('2d')!.drawImage(img, 0, 0, c.width, c.height)
      const out = c.toDataURL('image/png'); if (out.length <= LIMIT) return out
    }
  } finally { URL.revokeObjectURL(url) }
  throw new Error('too large')
}
const today = new Date(), later = new Date(+today + 14 * 864e5)
const LINE = { id: 'l1', name: 'Consulting, two days', qty: 2, unit: 'day', unit_price: 900, unit_cost: 0, discount_pct: 0, tax_rate: 0, amount: 1800 } as unknown as Row
export function CompanyDetails() { const me = useMe().data; return me ? <Form me={me} /> : <Skeleton className="h-96" /> }
function Form({ me }: { me: Me }) {
  const now = ((me.org.settings?.branding ?? {}) as Details), old = typeof now.address === 'string' ? { street: now.address as string } : now.address ?? {}
  const init = { logo: now.logo ?? null, color: now.color ?? null, vat_number: now.vat_number ?? '', reg_number: now.reg_number ?? '', email: now.email ?? '', phone: now.phone ?? '', e_address: now.e_address ?? '', bank_details: now.bank_details ?? '', address: Object.fromEntries(LINES.map(([k]) => [k, old[k] ?? ''])) as Record<string, string> }
  const [v, set] = useState(init), file = useRef<HTMLInputElement>(null), save = useAction((b: object) => api.patch('/org', { settings: { branding: b } }), ['me', 'documents', 'setup'], true)
  const err = save.error instanceof ApiError ? save.error : null, e = (f: string) => (err?.field === `settings.branding.${f}` ? err.message : undefined), dirty = JSON.stringify(v) !== JSON.stringify(init)
  const go = () => { const address = Object.fromEntries(Object.entries(v.address).map(([k, x]) => [k, x.trim()]).filter(([, x]) => x)); save.mutate({ logo: v.logo, color: v.color, vat_number: v.vat_number.trim() || null, reg_number: v.reg_number.trim() || null, email: v.email.trim() || null, phone: v.phone.trim() || null, e_address: v.e_address.trim() || null, bank_details: v.bank_details.trim() || null, address: Object.keys(address).length ? address : null }, { onSuccess: () => toast.success('Your papers are up to date') }) }
  const pick = async (f?: File) => { if (!f) return; try { const logo = await shrink(f); set((x) => ({ ...x, logo })) } catch { toast.error('That picture can’t be used', { description: 'Try a PNG or JPEG.' }) } }
  const org = { name: me.org.name, logo: v.logo ?? undefined, color: v.color ?? undefined, vat_number: v.vat_number || undefined, bank_details: v.bank_details || undefined, address: v.address }
  return <Panel title="Company details" body="What your invoices, quotes and contracts say about you. Papers that were already sent as a file keep what they said."><div className="grid grid-cols-1 items-start gap-8 xl:grid-cols-2">
    <form className="grid grid-cols-1 gap-4 sm:grid-cols-2" onSubmit={(x) => { x.preventDefault(); go() }}>{err && !err.field?.startsWith('settings.branding.') && <p role="alert" className="text-sm text-danger sm:col-span-2">{err.message}</p>}
      <div className="flex flex-wrap items-center gap-3 sm:col-span-2"><div className="grid h-16 w-40 place-items-center overflow-hidden rounded-md border border-line bg-white p-2">{v.logo ? <img src={v.logo} alt="Your logo" className="max-h-full max-w-full object-contain" /> /* eslint-disable-line @next/next/no-img-element */ : <span className="text-xs text-[#55605a]">No logo yet</span>}</div>
        <input data-action="settings.company.logo-file" ref={file} type="file" accept="image/png,image/jpeg,image/webp" className="sr-only" tabIndex={-1} aria-label="Logo" onChange={(x) => { void pick(x.target.files?.[0]); x.target.value = '' }} /><Button data-action="settings.company.logo" icon={ImageUp} onClick={() => file.current?.click()}>{v.logo ? 'Change logo' : 'Add a logo'}</Button>{v.logo && <Button data-action="settings.company.logo-remove" variant="ghost" icon={Trash2} onClick={() => set({ ...v, logo: null })}>Remove</Button>}
        <span className="flex items-center gap-2 text-sm"><ColorButton label="Colour of your papers" value={v.color ?? '#17211d'} auto={v.color ? 'Black' : null} onPick={(color) => set({ ...v, color: color || null })} />Colour of headings</span>{(e('logo') ?? e('color')) && <p role="alert" className="w-full text-sm text-danger">{e('logo') ?? e('color')}</p>}</div>
      {LINES.map(([k, l]) => <FormField key={k} data-item={k} label={l} className={k === 'street' ? 'sm:col-span-2' : ''} error={k === 'street' ? e('address') : undefined}>{(p) => <Input data-action="settings.company.address" {...p} maxLength={200} autoComplete="off" value={v.address[k]} onChange={(x) => set({ ...v, address: { ...v.address, [k]: x.target.value } })} />}</FormField>)}
      <FormField label="Tax number" hint="Such as your VAT number" error={e('vat_number')}>{(p) => <Input data-action="settings.company.tax-number" {...p} maxLength={40} value={v.vat_number} onChange={(x) => set({ ...v, vat_number: x.target.value })} />}</FormField>
      {MORE.map(([k, l, hint]) => <FormField key={k} data-item={k} label={l} hint={hint} error={e(k)}>{(p) => <Input data-action="settings.company.more" {...p} type={k === 'email' ? 'email' : 'text'} maxLength={k === 'email' ? 200 : 40} value={v[k]} onChange={(x) => set({ ...v, [k]: x.target.value })} />}</FormField>)}
      <FormField label="Payment details" className="sm:col-span-2" hint="How clients pay you. Shown on every invoice; the other admins are told when this changes." error={e('bank_details')}>{(p) => <Textarea data-action="settings.company.payment-details" {...p} rows={4} maxLength={1000} placeholder={'Account holder\nIBAN\nBIC and bank'} value={v.bank_details} onChange={(x) => set({ ...v, bank_details: x.target.value })} />}</FormField>
      <div className="flex gap-2 sm:col-span-2"><Button data-action="settings.company.save" type="submit" variant="primary" disabled={!dirty} loading={save.isPending}>Save details</Button>{dirty && <Button data-action="settings.company.cancel" variant="ghost" onClick={() => set(init)}>Cancel</Button>}</div></form>
    <figure className="min-w-0"><figcaption className="mb-2 text-sm font-medium text-ink-2">How an invoice looks</figcaption><div className="overflow-hidden rounded-lg border border-line shadow-sm"><DocumentPaper data={{ client_order: null, company: { name: 'Example client' } as unknown as Row, contact: null, lines: [LINE], org, document: { id: 'example', kind: 'invoice', number: 'INV-0001', status: 'sent', currency: me.org.base_currency, issue_date: iso(today), due_date: iso(later), discount_pct: 0, paid_total: 0, balance: 1800, total: 1800 } as unknown as Row }} /></div></figure>
  </div></Panel>
}
