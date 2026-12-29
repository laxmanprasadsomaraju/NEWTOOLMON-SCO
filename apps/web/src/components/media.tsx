'use client'
/** Showing files and web addresses in place: one viewer and one card, used wherever either can appear. */
import { ChevronLeft, ChevronRight, Download, ExternalLink, File as FileIcon, FileSpreadsheet, FileText, FileVideo, Music, Play } from 'lucide-react'
import { useEffect, useState, type SyntheticEvent } from 'react'
import { cn } from '@/lib/format'
import { embedFor } from '@/lib/embeds'
import { Dialog, Empty, IconButton, Spinner } from '@/components/ui'
export type MediaFile = { id: string; name: string; mime: string; url: string; size?: number | string | null }
export const bytes = (n: unknown) => { const v = Number(n ?? 0); return v >= 1048576 ? `${(v / 1048576).toFixed(1)} MB` : v >= 1024 ? `${Math.round(v / 1024)} KB` : `${v} B` }
export const fileIcon = (mime: string) => (mime.startsWith('video/') ? FileVideo : mime.startsWith('audio/') ? Music : /sheet|excel|csv/.test(mime) ? FileSpreadsheet : /pdf|word|text/.test(mime) ? FileText : FileIcon)

/** Loaded as bytes and shown from a blob, so an uploaded file can never run as a page of this site. */
export function PdfFrame({ url, name, className }: { url: string; name: string; className?: string }) {
  const [src, setSrc] = useState<string | null>(null), [error, setError] = useState(false)
  useEffect(() => { let live = true, made = ''; setSrc(null); setError(false); fetch(url).then((r) => { if (!r.ok) throw new Error(); return r.arrayBuffer() }).then((b) => { if (live) setSrc((made = URL.createObjectURL(new Blob([b], { type: 'application/pdf' })))) }).catch(() => live && setError(true)); return () => { live = false; if (made) URL.revokeObjectURL(made) } }, [url])
  return error ? <p className="text-sm text-ink-2">The preview could not be loaded. Download the file instead.</p> : src ? <iframe title={name} src={src} className={cn('h-[68vh] w-full rounded', className)} /> : <Spinner />
}
function TextFrame({ url }: { url: string }) {
  const [text, setText] = useState<string | null>(null); useEffect(() => { let live = true; fetch(url).then((r) => (r.ok ? r.text() : Promise.reject(new Error()))).then((t) => live && setText(t.slice(0, 200_000))).catch(() => live && setText('The preview could not be loaded.')); return () => { live = false } }, [url])
  return text === null ? <Spinner /> : <pre className="max-h-[68vh] w-full overflow-auto p-3 text-left text-xs whitespace-pre-wrap">{text}</pre>
}
/** A recording made in the browser doesn't say how long it is until its end has been looked at. */
const measure = (e: SyntheticEvent<HTMLMediaElement>) => { const m = e.currentTarget; if (Number.isFinite(m.duration)) return; m.addEventListener('durationchange', () => { m.currentTime = 0 }, { once: true }); m.currentTime = 1e7 }
export function MediaBody({ f }: { f: MediaFile }) {
  if (f.mime.startsWith('image/') && f.mime !== 'image/svg+xml') return <img src={f.url} alt={f.name} className="max-h-[68vh] max-w-full rounded" /> // eslint-disable-line @next/next/no-img-element
  if (f.mime === 'application/pdf') return <PdfFrame url={f.url} name={f.name} />
  if (f.mime === 'video/mp4' || f.mime === 'video/webm') return <video src={f.url} onLoadedMetadata={measure} controls className="max-h-[68vh] max-w-full" />
  if (f.mime.startsWith('audio/')) return <audio src={f.url} onLoadedMetadata={measure} controls className="w-full max-w-md" />
  if (f.mime === 'text/plain') return <TextFrame url={f.url} />
  return <Empty icon={fileIcon(f.mime)} title="No preview for this kind of file" body="Download it to open it." />
}
export function MediaViewer({ files, at, onAt, onClose }: { files: MediaFile[]; at: number; onAt: (i: number) => void; onClose: () => void }) {
  const f = files[at], go = (d: number) => onAt((at + d + files.length) % files.length); if (!f) return null
  return <Dialog data-action="media.of-download" open onOpenChange={(v) => !v && onClose()} title={f.name} size="xl" description={f.size ? bytes(f.size) : undefined}><div onKeyDown={(e) => { if (files.length > 1 && e.key === 'ArrowLeft') go(-1); if (files.length > 1 && e.key === 'ArrowRight') go(1) }}>
    <div className="mb-3 flex items-center gap-2">{files.length > 1 && <span className="flex items-center text-sm text-ink-2"><IconButton data-action="media.previous-file" label="Previous file" icon={ChevronLeft} onClick={() => go(-1)} />{at + 1} of {files.length}<IconButton data-action="media.next-file" label="Next file" icon={ChevronRight} onClick={() => go(1)} /></span>}<a data-action="media.download" className="inline-flex h-7.5 items-center gap-1.5 rounded-md border border-line-strong px-2.5 text-sm font-medium hover:bg-sunken" href={`${f.url}?download=true`} download={f.name}><Download className="size-4" />Download</a></div>
    <div className="grid min-h-60 place-items-center rounded-lg bg-sunken p-2"><MediaBody key={f.id} f={f} /></div></div></Dialog>
}
/** Pictures as pictures, everything else as a named tile. Opens the viewer at the one chosen. */
export function MediaGrid({ files, className }: { files: MediaFile[]; className?: string }) {
  const [at, setAt] = useState<number | null>(null); if (!files.length) return null
  return <><ul className={cn('grid grid-cols-[repeat(auto-fill,minmax(132px,1fr))] gap-2', className)}>{files.map((f, i) => { const I = fileIcon(f.mime); return <li key={f.id} data-item={f.id}><button data-action="media.open-name" type="button" onClick={() => setAt(i)} className="group block w-full overflow-hidden rounded-lg border border-line bg-surface text-left hover:border-ink-3"><span className="grid aspect-4/3 place-items-center overflow-hidden bg-sunken">{f.mime.startsWith('image/') && f.mime !== 'image/svg+xml' ? <img src={f.url} alt="" loading="lazy" className="size-full object-cover" /> : <I className="size-7 text-ink-3" />}</span>{/* eslint-disable-line @next/next/no-img-element */}<span className="block truncate px-2 pt-1.5 text-sm font-medium">{f.name}</span><span className="block px-2 pb-1.5 text-xs text-ink-3">{f.size ? bytes(f.size) : ''}</span></button></li> })}</ul>{at !== null && <MediaViewer files={files} at={at} onAt={setAt} onClose={() => setAt(null)} />}</>
}
/** A web address that can play here. The other site hears nothing until someone presses play. */
export function LinkCard({ href, label }: { href: string; label?: string }) {
  const e = embedFor(href), [on, setOn] = useState(false), host = (() => { try { return new URL(href).hostname.replace(/^www\./, '') } catch { return href } })()
  const link = <a data-action="media.external-link" href={href} target="_blank" rel="noopener noreferrer nofollow" className="flex min-w-0 flex-1 items-center gap-2 !no-underline"><ExternalLink className="size-4 shrink-0 text-ink-3" /><span className="min-w-0"><span className="block truncate text-sm font-medium text-ink">{label && label !== href ? label : e?.from ?? host}</span><span className="block truncate text-xs text-ink-3">{href.replace(/^https?:\/\//, '')}</span></span></a>
  if (!e) return <span className="my-1.5 flex max-w-xl rounded-lg border border-line bg-surface px-3 py-2">{link}</span>
  return <span className="my-1.5 block max-w-xl overflow-hidden rounded-lg border border-line bg-surface">{on && <span className={cn('grid place-items-center bg-sunken', e.kind === 'frame' && (e.tall ? 'h-[60vh]' : 'aspect-video'))}>{e.kind === 'frame' ? <iframe title={label || e.from} src={e.src} sandbox="allow-scripts allow-same-origin allow-popups allow-presentation" allow="fullscreen; picture-in-picture" referrerPolicy="strict-origin-when-cross-origin" className="size-full border-0" /> : e.kind === 'image' ? <img src={e.src} alt={label ?? ''} referrerPolicy="no-referrer" className="max-h-[60vh] max-w-full" /> : e.kind === 'video' ? <video src={e.src} controls className="max-h-[60vh] w-full" /> : <audio src={e.src} controls className="m-3 w-full" />}</span>}{/* eslint-disable-line @next/next/no-img-element */}
    <span className="flex items-center gap-3 px-3 py-2">{link}<button data-action="media.hide" type="button" onClick={() => setOn(!on)} className="inline-flex h-7.5 shrink-0 items-center gap-1.5 rounded-md border border-line-strong px-2.5 text-sm font-medium hover:bg-sunken">{!on && <Play className="size-3.5" />}{on ? 'Hide' : 'Show here'}</button></span></span>
}
/** A file mentioned in a text, shown where it is mentioned. */
export function InlineFile({ f }: { f: MediaFile }) {
  const [open, setOpen] = useState(false), I = fileIcon(f.mime)
  return <span className="my-1.5 block">{f.mime.startsWith('image/') ? <button data-action="media.open" type="button" onClick={() => setOpen(true)} aria-label={`Open ${f.name}`} className="block overflow-hidden rounded-lg border border-line"><img src={f.url} alt={f.name} loading="lazy" className="max-h-80 max-w-full" /></button> /* eslint-disable-line @next/next/no-img-element */
    : f.mime.startsWith('video/') ? <video src={f.url} onLoadedMetadata={measure} controls preload="metadata" className="max-h-80 max-w-full rounded-lg border border-line" /> : f.mime.startsWith('audio/') ? <audio src={f.url} onLoadedMetadata={measure} controls preload="metadata" className="w-full max-w-md" />
    : <button data-action="media.inline-file.open-name" type="button" onClick={() => setOpen(true)} className="inline-flex max-w-full items-center gap-2 rounded-lg border border-line bg-surface px-3 py-2 text-sm font-medium hover:border-ink-3"><I className="size-4 shrink-0 text-ink-3" /><span className="truncate">{f.name}</span></button>}{open && <MediaViewer files={[f]} at={0} onAt={() => {}} onClose={() => setOpen(false)} />}</span>
}
