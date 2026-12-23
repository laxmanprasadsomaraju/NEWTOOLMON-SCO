'use client'
import { useRef, type ReactNode } from 'react'
import { PdfPages, usePdf, useWidth } from '@/components/agreements/pdf-pages'
import { Button, Skeleton } from '@/components/ui'
import { useWords } from './words'
export function PdfView({ src, overlay, onSeen, zoom = 1 }: { src: string; overlay?: (n: number) => ReactNode; onSeen?: (n: number, on: boolean) => void; zoom?: number }) {
  const { t } = useWords(), box = useRef<HTMLDivElement>(null), room = useWidth(box), pdf = usePdf(src)
  return <div ref={box} tabIndex={0} role="region" aria-label={t('document')} className="overflow-x-auto pb-2">{pdf.error ? <div role="alert" className="card grid justify-items-center gap-3 p-6 text-center"><p>{t('err_generic')}</p><Button data-action="sign.pdf-view.press" onClick={pdf.retry}>{t('retry')}</Button></div> : !pdf.doc || !room ? <Skeleton className="aspect-[1/1.41] w-full" /> : <PdfPages doc={pdf.doc} sizes={pdf.sizes!} width={Math.floor(Math.min(900, room - 2) * zoom)} overlay={overlay} onSeen={onSeen} label={(n, of) => t('page', { n, total: of })} />}</div>
}
