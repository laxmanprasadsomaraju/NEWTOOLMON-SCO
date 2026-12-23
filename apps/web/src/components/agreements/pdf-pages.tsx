'use client'
import type { PDFDocumentProxy } from 'pdfjs-dist'
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react'
import { drawPage, openPdf, pageSizes, pageText } from '@/lib/agreements/pdf'
import { Skeleton } from '@/components/ui'

export type Size = { w: number; h: number }
/** Loads a document once; `src` null means there is none yet. */
export function usePdf(src: string | null) {
  const [s, set] = useState<{ doc?: PDFDocumentProxy; sizes?: Size[]; error?: Error }>({}), [again, retry] = useState(0)
  useEffect(() => { if (!src) return; let gone = false, open: PDFDocumentProxy | undefined; set({}); void (async () => { try { const doc = await openPdf(src); open = doc; if (gone) return void doc.loadingTask.destroy(); const sizes = await pageSizes(doc); if (!gone) set({ doc, sizes }) } catch (e) { if (!gone) set({ error: e instanceof Error ? e : new Error('The document could not be loaded.') }) } })(); return () => { gone = true; void open?.loadingTask.destroy() } }, [src, again])
  return { ...s, retry: () => retry((n) => n + 1) }
}
/** Width an element gives its content, kept up to date. */
export function useWidth(ref: RefObject<HTMLElement | null>, start = 0) {
  const [w, set] = useState(start); useLayoutEffect(() => { const el = ref.current; if (!el) return; const read = () => set(el.clientWidth); read(); const ro = new ResizeObserver(read); ro.observe(el); return () => ro.disconnect() }, [ref]); return w
}
function Page({ doc, n, width, size, label, children, onSeen, className }: { doc: PDFDocumentProxy; n: number; width: number; size: Size; label: string; children?: ReactNode; onSeen?: (n: number, on: boolean) => void; className?: string }) {
  const box = useRef<HTMLDivElement>(null), canvas = useRef<HTMLCanvasElement>(null), [near, setNear] = useState(false), [drawn, setDrawn] = useState(false), [text, setText] = useState(''), seen = useRef(onSeen); seen.current = onSeen
  useEffect(() => { const el = box.current!; const a = new IntersectionObserver(([e]) => setNear(e!.isIntersecting), { rootMargin: '800px 0px' }), b = new IntersectionObserver(([e]) => seen.current?.(n, e!.isIntersecting), { rootMargin: '-45% 0px -45% 0px' }); a.observe(el); b.observe(el); return () => { a.disconnect(); b.disconnect() } }, [n])
  useEffect(() => { if (!near || !width) return; let stop = () => {}, gone = false; void doc.getPage(n).then(async (p) => { if (gone || !canvas.current) return; const d = drawPage(p, canvas.current, width); stop = d.cancel; await d.done; if (!gone) { setDrawn(true); setText(await pageText(p)) } }).catch(() => {}); return () => { gone = true; stop() } }, [near, width, doc, n])
  return <div ref={box} data-page={n} role="group" aria-label={label} className={`relative mx-auto overflow-hidden bg-white shadow-1 outline-1 outline-line ${className ?? ''}`} style={{ width, height: (width * size.h) / size.w }}><canvas ref={canvas} aria-hidden className="absolute inset-0 size-full" />{!drawn && <Skeleton className="absolute inset-0 rounded-none bg-[#eee]" />}{text && <p className="sr-only whitespace-pre-line">{text}</p>}{children}</div>
}
/** Every page at one width, drawn as it comes near. Children sit on top, positioned in percent. */
export function PdfPages({ doc, sizes, width, overlay, onSeen, label = (n, of) => `Page ${n} of ${of}`, pageClass }: { doc: PDFDocumentProxy; sizes: Size[]; width: number; overlay?: (page: number) => ReactNode; onSeen?: (page: number, on: boolean) => void; label?: (n: number, of: number) => string; pageClass?: string }) {
  return <div className="grid justify-center gap-4">{sizes.map((s, i) => <Page key={i} doc={doc} n={i + 1} width={width} size={s} label={label(i + 1, sizes.length)} onSeen={onSeen} className={pageClass}>{overlay?.(i + 1)}</Page>)}</div>
}
