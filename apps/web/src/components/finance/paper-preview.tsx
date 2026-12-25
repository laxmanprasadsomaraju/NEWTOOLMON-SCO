'use client'
import type { PDFDocumentProxy } from 'pdfjs-dist'
import { useEffect, useRef, useState } from 'react'
import { ApiError } from '@/lib/api'
import { openPdf, pageSizes } from '@/lib/agreements/pdf'
import { PdfPages, useWidth, type Size } from '@/components/agreements/pdf-pages'
import { ErrorState, Skeleton } from '@/components/ui'

/** Files come back as bytes, so they need their own call next to `api`. */
export async function fetchFile(path: string, body?: unknown): Promise<{ blob: Blob; name: string }> {
  const r = await fetch(`/api/v1${path}`, { method: body === undefined ? 'GET' : 'POST', credentials: 'same-origin', headers: { 'x-keystead': '1', ...(body !== undefined && { 'content-type': 'application/json' }) }, body: body === undefined ? undefined : JSON.stringify(body) }).catch(() => { throw new ApiError(0, 'offline', "Can't reach the server. Check your connection and try again.") })
  if (!r.ok) { const e = (await r.json().catch(() => null))?.error; throw new ApiError(r.status, e?.code ?? 'error', e?.message ?? `The server returned an error (${r.status})`, e?.field) }
  const m = /filename\*=UTF-8''([^;]+)/.exec(r.headers.get('content-disposition') ?? ''); return { blob: await r.blob(), name: m ? decodeURIComponent(m[1]!) : 'document.pdf' }
}
export async function saveFile(path: string, body?: unknown) {
  const f = await fetchFile(path, body), url = URL.createObjectURL(f.blob), a = document.createElement('a'); a.href = url; a.download = f.name; document.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(url), 10_000)
}
/** The real file, drawn again whenever `input` changes. The last good one stays until the next is ready, so nothing flickers. */
export function PaperPreview({ path, input, max = 820, first, label }: { path: string; input?: unknown; max?: number; /** Only the first page. */ first?: boolean; label: string }) {
  const box = useRef<HTMLDivElement>(null), width = useWidth(box), [now, setNow] = useState<{ doc: PDFDocumentProxy; sizes: Size[] } | null>(null), [error, setError] = useState<unknown>(null), [busy, setBusy] = useState(true), [again, retry] = useState(0), shown = useRef<PDFDocumentProxy | null>(null)
  const key = JSON.stringify([path, input])
  useEffect(() => {
    let gone = false; setBusy(true)
    const t = setTimeout(() => void (async () => {
      try {
        const { blob } = await fetchFile(path, input), doc = await openPdf(new Uint8Array(await blob.arrayBuffer())), sizes = await pageSizes(doc); if (gone) return void doc.loadingTask.destroy()
        const old = shown.current; shown.current = doc; setNow({ doc, sizes: first ? sizes.slice(0, 1) : sizes }); setError(null); if (old) setTimeout(() => void old.loadingTask.destroy(), 1000)
      } catch (e) { if (!gone) setError(e) } finally { if (!gone) setBusy(false) }
    })(), shown.current ? 250 : 0)
    return () => { gone = true; clearTimeout(t) }
  }, [key, again]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => () => { void shown.current?.loadingTask.destroy(); shown.current = null }, [])
  return <div ref={box} role="region" aria-label={label} aria-busy={busy} className="min-w-0">
    {error && !now ? <ErrorState error={error} retry={() => retry((n) => n + 1)} /> : <>{!!error && <p role="alert" className="mb-3 rounded-md bg-danger-soft px-3 py-2 text-sm text-danger">{error instanceof Error ? error.message : 'The preview could not be made.'}</p>}{now && width ? <PdfPages key={now.doc.fingerprints[0]} doc={now.doc} sizes={now.sizes} width={Math.min(max, width)} /> : <Skeleton className="mx-auto aspect-[1/1.41] w-full" />}</>}
  </div>
}
