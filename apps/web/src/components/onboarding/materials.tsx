'use client'
/** What a step shows, right where it is needed: a page of our own, a file, a recording or a website. */
import { useQuery } from '@tanstack/react-query'
import { ChevronDown, ExternalLink, FileText, Folder, Lock, MessageCircleQuestion, Table2, type LucideIcon } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import { embedFor } from '@/lib/embeds'
import { cn, date } from '@/lib/format'
import { bytes, fileIcon, MediaBody, MediaViewer } from '@/components/media'
import { RichText, type JSONDoc } from '@/components/editor'
import { Button, buttonClass, Skeleton } from '@/components/ui'
import type { Shown } from './lib'

const ICON: Record<string, LucideIcon> = { doc: FileText, folder: Folder, board: Table2, item: Table2 }
export function Materials({ l, open, onAsk }: { l: Shown[]; /** Show the only one straight away. */ open?: boolean; onAsk?: (m: Shown) => void }) {
  if (!l.length) return null
  return <ul className="grid grid-cols-1 gap-2">{l.map((m) => <li key={m.id} data-item={m.id}><One m={m} open={!!open && l.length === 1} onAsk={onAsk} /></li>)}</ul>
}
function One({ m, open: start, onAsk }: { m: Shown; open: boolean; onAsk?: (m: Shown) => void }) {
  const [open, setOpen] = useState(start), [big, setBig] = useState(false), embed = m.url ? embedFor(m.url) : null, host = m.url ? new URL(m.url).hostname.replace(/^www\./, '') : ''
  if (!m.open) return <p className="flex items-center gap-2.5 rounded-lg border border-dashed border-line-strong px-3 py-2.5 text-sm text-ink-2"><Lock aria-hidden className="size-4 shrink-0 text-ink-3" /><span className="min-w-0 flex-1">{m.title || (m.there ? 'Something you can’t open yet' : 'Something that is no longer there')}<span className="block text-xs">{m.there ? 'You don’t have access to this yet.' : 'This is no longer there.'}</span></span>{onAsk && <Button data-action="onboarding.material.ask-access" size="xs" onClick={() => onAsk(m)}>Say so</Button>}</p>
  const file = m.kind === 'file' ? { id: m.of!, name: m.title, mime: m.mime ?? '', url: `/api/v1/files/${m.of}/content`, size: m.size } : null, inline = m.kind === 'doc' || !!embed || (!!file && /^(image\/(?!svg)|video\/(mp4|webm)|audio\/|application\/pdf|text\/plain)/.test(file.mime))
  const I = file ? fileIcon(file.mime) : ICON[m.kind] ?? ExternalLink, sub = m.kind === 'doc' ? `Page, version ${m.now ?? 1}${m.updated_at ? `, changed ${date(m.updated_at)}` : ''}` : file ? bytes(file.size) : m.kind === 'folder' ? 'Folder' : m.kind === 'board' ? 'Board' : m.kind === 'item' ? 'Task' : embed?.from ?? host
  const out = cn(buttonClass({ size: 'xs' }), 'no-underline')
  return <div className="overflow-hidden rounded-lg border border-line bg-surface">
    <div className="flex min-h-12 items-center gap-2.5 py-1.5 pr-2 pl-3">
      <button type="button" data-action="onboarding.material.open" disabled={!inline} aria-expanded={inline ? open : undefined} onClick={() => setOpen(!open)} className="flex min-w-0 flex-1 items-center gap-2.5 text-left"><I aria-hidden className="size-4 shrink-0 text-ink-3" /><span className="min-w-0 flex-1"><span className="block truncate text-sm font-medium">{m.title}</span><span className="block truncate text-xs text-ink-2">{sub}</span></span>{inline && <ChevronDown aria-hidden className={cn('size-4 shrink-0 text-ink-3 transition-transform', open && 'rotate-180')} />}</button>
      {onAsk && <Button data-action="onboarding.material.ask" size="icon" variant="ghost" icon={MessageCircleQuestion} aria-label={`Ask about ${m.title}`} title="Ask about this" onClick={() => onAsk(m)} />}
      {m.url ? <a data-action="onboarding.material.website" className={out} href={m.url} target="_blank" rel="noopener noreferrer">Open<ExternalLink /></a> : file ? <Button data-action="onboarding.material.full" size="xs" onClick={() => setBig(true)}>Open</Button> : m.path && <Link data-action="onboarding.material.page" className={out} href={m.path}>Open</Link>}</div>
    {open && inline && <div className="border-t border-line">{m.kind === 'doc' ? <Page id={m.of!} /> : file ? <div className="grid place-items-center bg-sunken p-2"><MediaBody f={file} /></div> : embed && <Embed e={embed} label={m.title} />}</div>}
    {big && file && <MediaViewer files={[file]} at={0} onAt={() => {}} onClose={() => setBig(false)} />}
  </div>
}
/** The other site hears nothing until somebody opens it here. */
const Embed = ({ e, label }: { e: NonNullable<ReturnType<typeof embedFor>>; label: string }) => <div className={cn('grid place-items-center bg-sunken', e.kind === 'frame' && (e.tall ? 'h-[60vh]' : 'aspect-video'))}>{e.kind === 'frame' ? <iframe title={label} src={e.src} sandbox="allow-scripts allow-same-origin allow-popups allow-presentation" allow="fullscreen; picture-in-picture" referrerPolicy="strict-origin-when-cross-origin" className="size-full border-0" /> : e.kind === 'image' ? <img src={e.src} alt={label} referrerPolicy="no-referrer" className="max-h-[60vh] max-w-full" /> : e.kind === 'video' ? <video src={e.src} controls className="max-h-[60vh] w-full" /> : <audio src={e.src} controls className="m-3 w-full" />}</div> // eslint-disable-line @next/next/no-img-element
function Page({ id }: { id: string }) {
  const q = useQuery({ queryKey: ['docs', 'row', id, 'shown'], queryFn: () => api.get<Row>(`/r/docs/${id}`), meta: { quiet: true } })
  if (q.error) return <p className="px-4 py-3 text-sm text-ink-2">This page can’t be shown here. Open it instead.</p>
  return q.data ? <div className="max-h-[70vh] overflow-y-auto px-5 py-4" tabIndex={0} role="region" aria-label={String(q.data.title)}>{q.data.content ? <RichText value={q.data.content as JSONDoc} /> : <p className="text-sm text-ink-2">This page is still empty.</p>}</div> : <div className="grid grid-cols-1 gap-2 p-4"><Skeleton className="h-4 w-1/2" /><Skeleton className="h-4" /><Skeleton className="h-4 w-4/5" /></div>
}
