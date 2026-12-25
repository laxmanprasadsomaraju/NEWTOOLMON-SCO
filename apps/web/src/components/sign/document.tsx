'use client'
import { ZoomIn, ZoomOut } from 'lucide-react'
import dynamic from 'next/dynamic'
import { useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { isEmpty, KIND, optionsOf } from '@/lib/agreements/fields'
import { cn } from '@/lib/format'
import { LANGUAGES } from '@/lib/i18n/sign'
import { Icon } from '@/components/icon'
import { IconButton, Skeleton } from '@/components/ui'
import type { Mark, MyField, Other, Request } from './types'
import { useWords } from './words'

const RichText = dynamic(() => import('@/components/editor').then((m) => m.RichText), { loading: () => <Skeleton className="h-96" /> }), Pdf = dynamic(() => import('./pdf-view').then((m) => m.PdfView), { loading: () => <Skeleton className="h-96" /> })
export type Answers = { values: Record<string, unknown>; marks: Partial<Record<'signature' | 'initials', Mark | null>>; pictures: Record<string, string | undefined> }

/** How an answer looks in the document. */
export function useShown() {
  const { t, date } = useWords()
  return (f: MyField, a: Answers): ReactNode => {
    if (f.kind === 'signature' || f.kind === 'initials') { const m = a.marks[f.kind]; if (m) return m.method === 'typed' ? <span className="signature">{m.text}</span> : <img src={m.image} alt={t(f.kind)} className="max-h-full max-w-full object-contain" />; if (f.image) return <img src={f.image} alt={t(f.kind)} className="max-h-full max-w-full object-contain" />; return f.text ? <span className="signature">{f.text}</span> : null }
    const v = a.values[f.id]; if (f.kind === 'checkbox') return v === true ? '✓' : null; if (isEmpty(v)) return null
    if (f.kind === 'image' || f.kind === 'stamp') { const src = a.pictures[f.id] ?? f.image; return src ? <img src={src} alt={f.label} className="max-h-full max-w-full object-contain" /> : t('saved') }
    if (f.kind === 'file') return t('saved'); if (f.kind === 'date') return date(String(v)); const label = (x: unknown) => optionsOf(f).find((o) => o.value === x)?.label ?? String(x)
    return Array.isArray(v) ? v.map(label).join(', ') : f.kind === 'radio' || f.kind === 'select' ? label(v) : String(v)
  }
}
const theirs = (o: Other) => (o.signature_image ? <img src={o.signature_image} alt={`${o.label}, ${o.by ?? ''}`} className="max-h-full max-w-full object-contain" /> : o.text ? <span className="signature">{o.text}</span> : o.value === 'true' ? '✓' : o.value)
export function SignDocument({ r, src, fields, answers, current, onPick, onSeen, editable }: { r: Request; src: string; fields: MyField[]; answers: Answers; current: string | null; onPick: (id: string) => void; onSeen: (page: number, on: boolean) => void; editable: boolean }) {
  const { t, money } = useWords(), show = useShown(), lang = r.agreement.language ?? undefined, dir = LANGUAGES[lang ?? '']?.dir ?? 'ltr', [zoom, setZoom] = useState(1), top = useRef<HTMLDivElement>(null)
  const chip = (f: MyField, style?: CSSProperties) => {
    const v = show(f, answers), on = current === f.id, fixed = !editable || (f.kind === 'date' && f.default_value === 'today'), cls = cn('inline-flex max-w-full items-center gap-1 scroll-mt-20 overflow-hidden rounded-[4px] border text-start leading-tight text-[#1a1408]', style ? 'absolute px-0.5 text-[11px]' : 'mx-0.5 min-h-8 px-2 align-middle', fixed ? 'border-transparent' : on ? 'z-10 border-[#0f6b56] bg-[#cfeee2] outline-2 outline-offset-1 outline-[#0f6b56]' : v ? 'border-[#8fb9ab] bg-[#eef7f3]' : 'border-[#c99a2e] bg-[#fff3cf]', !style && !v && 'border-dashed')
    const label = f.label || KIND[f.kind]?.label, inside = v ? <><span className="sr-only">{label}: </span>{v}</> : <><Icon name={KIND[f.kind]?.icon} className="size-3.5 shrink-0" /><span className="truncate">{label}{f.required && <><span aria-hidden> *</span><span className="sr-only">, {t('required')}</span></>}</span></>
    return fixed ? <span key={f.id} id={`doc-${f.id}`} className={cls} style={style}>{inside}</span> : <button data-action="sign.document.pick" key={f.id} data-item={f.id} type="button" id={`doc-${f.id}`} aria-current={on || undefined} className={cls} style={style} onClick={() => onPick(f.id)}>{inside}</button>
  }
  if (r.agreement.format === 'pdf') return <div ref={top} className="min-w-0"><div className="mb-3 flex justify-end gap-1"><IconButton data-action="sign.document.zoom-out" label={t('zoom_out')} icon={ZoomOut} disabled={zoom <= 1} onClick={() => setZoom((z) => Math.max(1, z - 0.5))} /><IconButton data-action="sign.document.zoom-in" label={t('zoom_in')} icon={ZoomIn} disabled={zoom >= 3} onClick={() => setZoom((z) => Math.min(3, z + 0.5))} /></div>
    <Pdf src={src} zoom={zoom} onSeen={onSeen} overlay={(n) => { const at = (b: { x?: number | null; y?: number | null; w?: number | null; h?: number | null }): CSSProperties => ({ left: `${(b.x ?? 0) * 100}%`, top: `${(b.y ?? 0) * 100}%`, width: `${(b.w ?? 0) * 100}%`, height: `${(b.h ?? 0) * 100}%` }); return <>{(r.others ?? []).filter((o) => o.page === n).map((o) => <span key={o.id} className="absolute flex items-center overflow-hidden px-0.5 text-[11px] leading-tight text-[#111]" style={at(o)}>{theirs(o)}</span>)}{fields.filter((f) => f.page === n).map((f) => chip(f, at(f)))}</> }} /></div>
  const words = { item: t('q_item'), qty: t('q_qty'), price: t('q_price'), amount: t('q_amount'), total: t('q_total'), subtotal: t('q_subtotal'), tax: t('q_tax'), optional: t('q_optional') }
  return <article lang={lang} dir={dir} className="light-paper rounded-lg border border-line bg-white px-5 py-7 text-[15px] text-[#17211d] shadow-1 sm:px-12 sm:py-12"><RichText value={r.agreement.content} render={(n, kids, key) => {
    if (n.type === 'field') { const id = String(n.attrs?.id ?? ''), f = fields.find((x) => x.node_id === id), o = r.others?.find((x) => x.node_id === id); return f ? chip(f) : o ? <span key={key} className="mx-0.5 inline-flex max-h-14 max-w-full items-center align-middle [&_img]:max-h-14">{theirs(o)}</span> : <span key={key} className="mx-0.5 inline-block min-w-24 border-b border-dotted border-[#777]">&nbsp;</span> }
    if (n.type === 'quote_table') return r.document ? <QuotePrint key={key} q={r.document} words={words} money={money} /> : null; if (n.type === 'clause') return <section key={key}>{kids}</section>; if (n.type === 'page_break') return <hr key={key} className="my-6 border-dashed" />
    if (n.type === 'image') { const f = String(n.attrs?.src ?? '').match(/\/files\/([0-9a-f-]{36})\//)?.[1], at = n.attrs?.textAlign; return f ? <img key={key} src={src.replace(/\/[^/]*$/, `/pictures/${f}`)} alt={String(n.attrs?.alt ?? '')} loading="lazy" className={cn('my-3 block h-auto max-w-full', at === 'center' ? 'mx-auto' : at === 'right' && 'ms-auto')} style={{ width: Number(n.attrs?.width) || undefined }} /> : null }
    return undefined
  }} /></article>
}
function QuotePrint({ q, words: l, money }: { q: NonNullable<Request['document']>; words: Record<string, string>; money: (v: unknown, c?: string) => string }) {
  const c = q.currency as string, lines = q.lines.filter((x) => !x.optional || x.selected), tax = Number(q.tax_total ?? 0), sum = (k: string, v: unknown, b?: boolean) => <tr key={k}><th scope="row" colSpan={3} className={cn('border-0! text-end!', !b && 'font-normal!')}>{k}</th><td className={cn('border-0! text-end! whitespace-nowrap', b && 'font-semibold')}>{money(v, c)}</td></tr>
  return <div className="my-4 overflow-x-auto"><table className="w-full text-sm"><thead><tr><th scope="col">{l.item}</th><th scope="col" className="text-end!">{l.qty}</th><th scope="col" className="text-end!">{l.price}</th><th scope="col" className="text-end!">{l.amount}</th></tr></thead><tbody>{lines.map((x, i) => <tr key={x.id ?? i}><td>{x.section && x.section !== lines[i - 1]?.section && <span className="block text-xs font-semibold">{x.section}</span>}<span className="font-medium">{x.name}</span>{x.description && <span className="block text-xs whitespace-pre-line text-[#4d5852]">{x.description}</span>}</td><td className="text-end! whitespace-nowrap">{Number(x.quantity ?? 0)}{x.unit ? ` ${x.unit}` : ''}</td><td className="text-end! whitespace-nowrap">{money(x.unit_price, c)}</td><td className="text-end! whitespace-nowrap">{money(x.amount, c)}</td></tr>)}</tbody><tfoot>{tax !== 0 && [sum(l.subtotal!, q.subtotal), sum(l.tax!, tax)]}{sum(l.total!, q.total, true)}</tfoot></table></div>
}
