'use client'
import { ImagePlus } from 'lucide-react'
import { useRef, useState } from 'react'
import { useAction } from '@/lib/data'
import { cn } from '@/lib/format'
import { embedUrl, type Settings } from '@/lib/widgets'
import { upload } from '@/components/business'
import { Button, FormField, Input, Select } from '@/components/ui'

const from = (s: Settings) => s.src ?? (s.file_id ? `/api/v1/files/${s.file_id}/content` : embedUrl(s.url))
export function PictureView({ s, title }: { s: Settings; title: string }) {
  const src = from(s), [bad, setBad] = useState<string | null>(null)
  if (!src) return null
  if (bad === src) return <p className="grid h-full place-items-center text-center text-sm text-ink-3">This picture isn’t there any more, or isn’t open to you.</p>
  // eslint-disable-next-line @next/next/no-img-element -- a file behind sign-in or another website, which the picture service can't fetch
  return <img src={src} alt={s.alt ?? title} referrerPolicy="no-referrer" loading="lazy" draggable={false} onError={() => setBad(src)} className={cn('size-full rounded', s.fit === 'cover' ? 'object-cover' : 'object-contain')} />
}
/** A picture from this computer, kept with the dashboard so that whoever opens it sees it, or one from the web. */
export function PictureForm({ s, set, dashboard }: { s: Settings; set: (p: Partial<Settings>) => void; dashboard?: string }) {
  const input = useRef<HTMLInputElement>(null), add = useAction((f: File) => upload(f, dashboard && 'dashboard', dashboard), [], true), wrong = s.url && !embedUrl(s.url)
  const take = (f?: File) => { if (f) add.mutate(f, { onSuccess: (r) => set({ file_id: r.id, url: undefined, alt: s.alt || f.name.replace(/\.\w+$/, '').replace(/[-_]+/g, ' ') }) }) }
  return <div className="grid gap-4"><div onDragOver={(e) => e.preventDefault()} onDrop={(e) => { e.preventDefault(); take(e.dataTransfer.files[0]) }} className="grid justify-items-center gap-2 rounded-lg border border-dashed border-line-strong p-5 text-center text-sm text-ink-2"><Button data-action="dashboards.picture.choose" icon={ImagePlus} loading={add.isPending} onClick={() => input.current?.click()}>{s.file_id ? 'Choose another picture' : 'Choose a picture'}</Button><span>or drop one here</span><input data-action="dashboards.picture.file" ref={input} type="file" accept="image/png,image/jpeg,image/webp,image/gif" hidden aria-label="Choose a picture" onChange={(e) => { take(e.target.files?.[0]); e.target.value = '' }} />{add.error && <p role="alert" className="text-danger">{add.error.message}</p>}</div>
    {!s.file_id && <FormField label="Or its address on the web" hint="Whoever opens the dashboard loads it from there." error={wrong ? 'Use an address that starts with https://' : undefined}>{(p) => <Input data-action="dashboards.picture.address" {...p} type="url" placeholder="https://" value={s.url ?? ''} onChange={(e) => set({ url: e.target.value || undefined })} />}</FormField>}
    <div className="grid gap-3 sm:grid-cols-2"><FormField label="What it shows" hint="Read aloud to people who can’t see it">{(p) => <Input data-action="dashboards.picture.alt" {...p} maxLength={300} value={s.alt ?? ''} onChange={(e) => set({ alt: e.target.value || undefined })} />}</FormField><FormField label="Size">{(p) => <Select data-action="dashboards.picture.fit" {...p} value={s.fit ?? 'contain'} options={[{ value: 'contain', label: 'Show all of it' }, { value: 'cover', label: 'Fill the widget' }]} onChange={(v) => set({ fit: v === 'cover' ? 'cover' : undefined })} />}</FormField></div></div>
}
