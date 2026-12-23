import type { PDFDocumentProxy, PDFPageProxy } from 'pdfjs-dist'
/**
 * Pages are drawn to a canvas and nothing else: no forms, scripts, links or HTML from the file ever reach the page.
 * Everything the renderer loads is copied to /pdfjs by next.config.ts, so nothing comes from elsewhere.
 */
let lib: Promise<typeof import('pdfjs-dist')> | null = null
const pdfjs = () => (lib ??= (import('pdfjs-dist/legacy/build/pdf.mjs') as Promise<typeof import('pdfjs-dist')>).then((m) => { m.GlobalWorkerOptions.workerSrc = '/pdfjs/pdf.worker.min.mjs'; return m }).catch((e) => { lib = null; throw e }))
export const MAX_PAGES = 500
export async function openPdf(src: string | Uint8Array): Promise<PDFDocumentProxy> {
  const m = await pdfjs(); let data: Uint8Array
  if (typeof src === 'string') { const r = await fetch(src, { credentials: 'same-origin' }); if (!r.ok) throw new Error((await r.json().catch(() => null))?.error?.message ?? 'The document could not be loaded.'); data = new Uint8Array(await r.arrayBuffer()) } else data = src
  const doc = await m.getDocument({ data, enableXfa: false, useWasm: false, stopAtErrors: false, maxImageSize: 50_000_000, cMapUrl: '/pdfjs/cmaps/', standardFontDataUrl: '/pdfjs/standard_fonts/', wasmUrl: '/pdfjs/wasm/' }).promise
  if (doc.numPages > MAX_PAGES) { void doc.loadingTask.destroy(); throw new Error(`This document has more than ${MAX_PAGES} pages.`) }
  return doc
}
/** Page size as shown, in points: after rotation and crop. Field positions are fractions of it. */
export const pageSize = (p: PDFPageProxy) => { const v = p.getViewport({ scale: 1 }); return { w: v.width, h: v.height } }
export async function pageSizes(doc: PDFDocumentProxy) { return Promise.all(Array.from({ length: doc.numPages }, async (_, i) => pageSize(await doc.getPage(i + 1)))) }
/** Draws one page `width` CSS pixels wide. Returns a way to stop, for pages scrolled past or resized. */
export function drawPage(page: PDFPageProxy, canvas: HTMLCanvasElement, width: number): { done: Promise<void>; cancel: () => void } {
  const base = page.getViewport({ scale: 1 }), dpr = Math.min(devicePixelRatio || 1, 2.5), scale = Math.min((width / base.width) * dpr, 4096 / Math.max(base.width, base.height)), vp = page.getViewport({ scale })
  canvas.width = Math.floor(vp.width); canvas.height = Math.floor(vp.height)
  const task = page.render({ canvas, viewport: vp, annotationMode: 1 }); return { done: task.promise.then(() => undefined, (e: Error) => { if (e.name !== 'RenderingCancelledException') throw e }), cancel: () => task.cancel() }
}
/** The words of a page in reading order, for screen readers and for finding places to sign. */
export async function pageText(page: PDFPageProxy): Promise<string> { const t = await page.getTextContent(); return t.items.map((i) => ('str' in i ? i.str + (i.hasEOL ? '\n' : '') : '')).join('').replace(/[ \t]+/g, ' ').trim() }
/** Any picture the browser can read, as a PNG no larger than `max`. Drawing it again also drops whatever else the file carried. */
export async function toPng(file: Blob, max = 1200): Promise<string> {
  const bmp = await createImageBitmap(file).catch(() => null); if (!bmp) throw new Error('image'); const k = Math.min(1, max / Math.max(bmp.width, bmp.height)), c = document.createElement('canvas')
  c.width = Math.max(1, Math.round(bmp.width * k)); c.height = Math.max(1, Math.round(bmp.height * k)); c.getContext('2d')!.drawImage(bmp, 0, 0, c.width, c.height); bmp.close(); return c.toDataURL('image/png')
}
