'use client'
/** Uploading, previewing, approving and marking up files attached to items. */
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Check, ChevronLeft, ChevronRight, Download, File as FileIcon, MessageSquarePlus, Trash2, Upload, X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { api, qs } from '@/lib/api'
import type { FileRow } from '@/lib/boards/types'
import { useAction } from '@/lib/data'
import { ago, cn } from '@/lib/format'
import { Button, Confirm, Dialog, Empty, IconButton, Input, Pill, Skeleton, Spinner } from '@/components/ui'
import { uploadTo } from '@/components/updates'
import { rows, useBoard } from './context'

export const fileUrl = (id: string, download = false) => `/api/v1/files/${id}/content${download ? '?download=true' : ''}`
export const bytes = (n: number) => (n < 1024 ? `${n} B` : n < 1048576 ? `${Math.round(n / 1024)} KB` : `${(n / 1048576).toFixed(1)} MB`)
type Note = { x: number; y: number; text: string }
export const useFiles = (p: { object_id?: string; board_id?: string }) => useQuery({ queryKey: ['files', p], queryFn: () => api.get<{ data: FileRow[] }>(`/files${qs({ ...p, ...(p.object_id ? { object_type: 'item' } : {}) })}`).then((r) => rows(r)) })
export function useUploader(itemId: string, column?: string) {
  const qc = useQueryClient(), { act } = useBoard(), [busy, setBusy] = useState(0)
  const upload = async (files: FileList | File[]) => { const l = [...files]; setBusy((n) => n + l.length); for (const f of l) { await uploadTo('item', itemId, f, column); setBusy((n) => n - 1) } await Promise.all([qc.invalidateQueries({ queryKey: ['files'] }), act.refresh()]) }
  return { upload, busy }
}
export function FileThumb({ f, className }: { f: FileRow; className?: string }) { return f.mime.startsWith('image/') ? <img src={fileUrl(f.id)} alt="" loading="lazy" className={cn('object-cover', className)} /> /* eslint-disable-line @next/next/no-img-element */ : <span className={cn('grid place-items-center bg-sunken text-ink-3', className)}><span className="grid justify-items-center gap-1"><FileIcon className="size-6" /><span className="max-w-20 truncate font-mono text-2xs uppercase">{f.name.split('.').pop()}</span></span></span> }

/** File list with a drop zone. `column` limits it to one column's files. */
export function FileList({ itemId, column, compact }: { itemId: string; column?: string; compact?: boolean }) {
  const { can } = useBoard(), q = useFiles({ object_id: itemId }), { upload, busy } = useUploader(itemId, column), [over, setOver] = useState(false), input = useRef<HTMLInputElement>(null), [open, setOpen] = useState<number | null>(null), list = (q.data ?? []).filter((f) => !column || f.column_key === column)
  return <div onDragOver={(e) => { if (can.items) { e.preventDefault(); setOver(true) } }} onDragLeave={() => setOver(false)} onDrop={(e) => { if (!can.items) return; e.preventDefault(); setOver(false); void upload(e.dataTransfer.files) }} className={cn('rounded-lg', over && 'outline-2 outline-accent outline-dashed')}>
    {q.isPending ? <Skeleton className="h-16" /> : <ul className="grid gap-1">{list.map((f, i) => <li key={f.id} data-item={f.id}><button data-action="boards.files.approved" onClick={() => setOpen(i)} className="flex w-full items-center gap-2.5 rounded-md p-1.5 text-left hover:bg-hover"><FileThumb f={f} className="size-9 shrink-0 rounded border border-line" /><span className="min-w-0 flex-1"><span className="block truncate text-sm font-medium">{f.name}</span><span className="text-xs text-ink-3">{bytes(f.size)} · {ago(f.created_at)}</span></span>{f.approved !== null && <Pill color={f.approved ? '#1f9d57' : '#c4342d'}>{f.approved ? 'Approved' : 'Changes asked'}</Pill>}</button></li>)}</ul>}
    {!q.isPending && !list.length && !compact && <Empty title="No files yet" body={can.items ? 'Drop files here or choose them from your computer.' : undefined} className="py-6" />}
    {can.items && <div className="mt-1.5"><Button data-action="boards.files.uploading" icon={Upload} loading={busy > 0} className={compact ? 'w-full' : ''} onClick={() => input.current?.click()}>{busy ? `Uploading ${busy}` : 'Choose files'}</Button><input data-action="boards.files.file" ref={input} type="file" multiple hidden onChange={(e) => { if (e.target.files) void upload(e.target.files); e.target.value = '' }} /></div>}
    {open !== null && list[open] && <FilePreview files={list} at={open} onAt={setOpen} onClose={() => setOpen(null)} />}
  </div>
}

export function FilePreview({ files, at, onAt, onClose }: { files: FileRow[]; at: number; onAt: (i: number) => void; onClose: () => void }) {
  const f = files[at]!, { can, act } = useBoard(), [marking, setMarking] = useState(false), [draft, setDraft] = useState<Note | null>(null), [ask, setAsk] = useState(false), notes = Array.isArray(f.annotations) ? (f.annotations as Note[]) : []
  const patch = useAction((b: object) => api.patch(`/files/${f.id}`, b), ['files']), del = useAction(() => api.del(`/files/${f.id}`), ['files']); const go = (d: number) => { setDraft(null); onAt((at + d + files.length) % files.length) }
  const image = f.mime.startsWith('image/')
  return <Dialog data-action="boards.files.of-download-click-the-image-to" open onOpenChange={(v) => !v && onClose()} title={f.name} size="xl" description={`${bytes(f.size)} · ${ago(f.created_at)}`}><div onKeyDown={(e) => { if (e.target instanceof HTMLInputElement) return; if (e.key === 'ArrowLeft') go(-1); if (e.key === 'ArrowRight') go(1) }}>
    <div className="mb-3 flex flex-wrap items-center gap-2">{files.length > 1 && <span className="flex items-center text-sm text-ink-2"><IconButton data-action="boards.files.previous-file" label="Previous file" icon={ChevronLeft} onClick={() => go(-1)} />{at + 1} of {files.length}<IconButton data-action="boards.files.next-file" label="Next file" icon={ChevronRight} onClick={() => go(1)} /></span>}<a data-action="boards.files.download" className="inline-flex h-7.5 items-center gap-1.5 rounded-md border border-line-strong px-2.5 text-sm font-medium hover:bg-sunken" href={fileUrl(f.id, true)} download={f.name}><Download className="size-4" />Download</a>
      {can.items && <>{image && <Button data-action="boards.files.click-the-image-to-add-a" icon={MessageSquarePlus} aria-pressed={marking} variant={marking ? 'primary' : 'secondary'} onClick={() => setMarking(!marking)}>{marking ? 'Click the image to add a note' : 'Add note'}</Button>}<Button data-action="boards.files.file-preview.approved" icon={Check} aria-pressed={f.approved === true} className={f.approved === true ? 'text-ok' : ''} onClick={() => patch.mutate({ approved: f.approved === true ? null : true })}>{f.approved === true ? 'Approved' : 'Approve'}</Button><Button data-action="boards.files.changes-asked" icon={X} aria-pressed={f.approved === false} className={f.approved === false ? 'text-danger' : ''} onClick={() => patch.mutate({ approved: f.approved === false ? null : false })}>{f.approved === false ? 'Changes asked' : 'Ask for changes'}</Button><Button data-action="boards.files.delete" variant="ghost" icon={Trash2} onClick={() => setAsk(true)}>Delete</Button></>}</div>
    <div className="grid min-h-60 place-items-center rounded-lg bg-sunken p-2">{image ? <div data-action="boards.files.open-name" className={cn('relative', marking && 'cursor-crosshair')} onClick={(e) => { if (!marking || e.target instanceof HTMLButtonElement) return; const r = e.currentTarget.getBoundingClientRect(); setDraft({ x: ((e.clientX - r.left) / r.width) * 100, y: ((e.clientY - r.top) / r.height) * 100, text: '' }) }}><img src={fileUrl(f.id)} alt={f.name} className="max-h-[62vh] max-w-full rounded" />{/* eslint-disable-line @next/next/no-img-element */}
      {[...notes, ...(draft ? [draft] : [])].map((n, i) => <span key={i} title={n.text} style={{ left: `${n.x}%`, top: `${n.y}%` }} className="absolute grid size-6 -translate-x-1/2 -translate-y-1/2 place-items-center rounded-full bg-signal text-xs font-bold text-white shadow-2">{i + 1}</span>)}</div>
      : f.mime === 'application/pdf' ? <PdfFrame id={f.id} name={f.name} /> : f.mime.startsWith('video/') ? <video src={fileUrl(f.id)} controls className="max-h-[62vh] max-w-full" /> : f.mime.startsWith('audio/') ? <audio src={fileUrl(f.id)} controls /> : <Empty icon={FileIcon} title="No preview for this kind of file" body="Download it to open it." />}</div>
    {draft && <form className="mt-3 flex gap-2" onSubmit={(e) => { e.preventDefault(); if (draft.text.trim()) patch.mutate({ annotations: [...notes, draft] }, { onSuccess: () => { setDraft(null); setMarking(false) } }) }}><Input data-action="boards.files.note" autoFocus aria-label={`Note ${notes.length + 1}`} placeholder="What should change here?" value={draft.text} onChange={(e) => setDraft({ ...draft, text: e.target.value })} /><Button data-action="boards.files.add-note" type="submit" variant="primary" className="h-8.5" loading={patch.isPending}>Add note</Button><Button data-action="boards.files.cancel" className="h-8.5" onClick={() => setDraft(null)}>Cancel</Button></form>}
    {notes.length > 0 && <ol className="mt-3 grid gap-1">{notes.map((n, i) => <li key={i} className="group flex items-center gap-2 text-sm"><span className="grid size-5 place-items-center rounded-full bg-signal text-2xs font-bold text-white">{i + 1}</span><span className="flex-1">{n.text}</span>{can.items && <Button data-action="boards.files.remove" size="xs" variant="ghost" onClick={() => patch.mutate({ annotations: notes.filter((_, j) => j !== i) })}>Remove</Button>}</li>)}</ol>}
    <Confirm data-action="boards.files.file-preview.delete" open={ask} onOpenChange={setAsk} title={`Delete ${f.name}?`} body="The file is removed from this item." action="Delete file" loading={del.isPending} onConfirm={() => del.mutate(undefined, { onSuccess: () => { setAsk(false); onClose(); void act.refresh() } })} />
  </div></Dialog>
}
/** Shown from a blob typed as PDF, so an uploaded file can never run as a page of this site. */
function PdfFrame({ id, name }: { id: string; name: string }) {
  const [url, setUrl] = useState<string | null>(null), [error, setError] = useState(false)
  useEffect(() => { let live = true, made = ''; setUrl(null); setError(false); fetch(fileUrl(id)).then((r) => { if (!r.ok) throw new Error(); return r.arrayBuffer() }).then((b) => { if (live) setUrl((made = URL.createObjectURL(new Blob([b], { type: 'application/pdf' })))) }).catch(() => live && setError(true)); return () => { live = false; if (made) URL.revokeObjectURL(made) } }, [id])
  return error ? <p className="text-sm text-ink-2">The preview could not be loaded. Download the file instead.</p> : url ? <iframe title={name} src={url} className="h-[64vh] w-full rounded" /> : <Spinner />
}
