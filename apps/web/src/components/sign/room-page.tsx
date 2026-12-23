'use client'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { CircleCheckBig, Circle, Download, FileText, LinkIcon, LockKeyhole, ReceiptText, StickyNote, X } from 'lucide-react'
import dynamic from 'next/dynamic'
import { useEffect, useRef, useState } from 'react'
import { api, ApiError, type Row } from '@/lib/api'
import type { Quote } from '@/lib/agreements/types'
import { FormField, Input, Skeleton, Textarea, Button } from '@/components/ui'
import { QuoteTable } from '@/components/agreements/quote-table'
import { Alert, Big, Note, Shell, useWords, WordsProvider, type Org } from './words'

const PdfView = dynamic(() => import('./pdf-view').then((m) => m.PdfView), { loading: () => <Skeleton className="h-96" /> })
type Entry = { id: string; kind: 'agreement' | 'document' | 'file' | 'link' | 'note' | 'milestone'; title: string; url?: string | null; body?: string | null; due_date?: string | null; done?: boolean; status?: string; file_url?: string; mime?: string; size?: number; document?: { document: Row; lines: Row[] } }
type Comment = { id: string; author: string; body: string; at: string; entry_id?: string | null }
type Room = { locked: boolean; org: Org; room: { name: string; welcome?: string | null; allow_download?: boolean; expires_at?: string | null }; entries?: Entry[]; comments?: Comment[] }
const ICON = { agreement: FileText, document: ReceiptText, file: FileText, link: LinkIcon, note: StickyNote, milestone: Circle }
/** Web addresses only: anything else typed into a link is shown as text. */
const web = (u?: string | null) => { try { const x = new URL(u ?? ''); return x.protocol === 'https:' || x.protocol === 'http:' ? x : null } catch { return null } }
export function RoomPage({ token }: { token: string }) { return <WordsProvider><Body token={token} /></WordsProvider> }
function Body({ token }: { token: string }) {
  const { t, date } = useWords(), qc = useQueryClient(), key = ['public-room', token], q = useQuery({ queryKey: key, queryFn: () => api.get<Room>(`/public/rooms/${token}`), retry: false, meta: { quiet: true } }), [open, setOpen] = useState<Entry | null>(null), r = q.data, seen = useRef(false)
  useEffect(() => { if (r && !r.locked && !seen.current) { seen.current = true; void api.post(`/public/rooms/${token}/view`, {}).catch(() => {}) } }, [r, token])
  if (q.error) return <Shell><Note icon={LinkIcon} tone="warn" title={t('gone_title')}><p className="text-ink-2">{t('gone_text')}</p></Note></Shell>
  if (!r) return <Shell wide><main className="mx-auto w-full max-w-4xl p-4" role="status" aria-label={t('loading')}><Skeleton className="h-96" /></main></Shell>
  if (r.locked) return <Shell org={r.org}><Lock token={token} name={r.room.name} onOpen={(x) => qc.setQueryData(key, x)} /></Shell>
  const all = r.entries ?? [], plan = all.filter((e) => e.kind === 'milestone'), docs = all.filter((e) => e.kind !== 'milestone' && e.kind !== 'note'), notes = all.filter((e) => e.kind === 'note')
  return <Shell org={r.org} wide><main className="mx-auto grid w-full max-w-4xl gap-8 px-4 py-8"><div><h1 className="text-2xl">{r.room.name}</h1>{r.room.welcome && <p className="mt-2 max-w-prose whitespace-pre-line text-ink-2">{r.room.welcome}</p>}</div>
    {notes.map((n) => <section key={n.id} className="max-w-prose"><h2 className="text-lg">{n.title}</h2><p className="mt-1 whitespace-pre-line">{n.body}</p></section>)}
    {plan.length > 0 && <section aria-labelledby="plan"><h2 id="plan" className="mb-2 text-lg">{t('room_plan')}</h2><ol className="card divide-y divide-line">{plan.map((m) => <li key={m.id} className="flex items-start gap-3 px-4 py-3">{m.done ? <CircleCheckBig className="mt-0.5 size-5 shrink-0 text-ok" aria-label={t('done')} /> : <Circle className="mt-0.5 size-5 shrink-0 text-ink-3" aria-hidden />}<div className="min-w-0 flex-1"><p>{m.title}</p>{m.body && <p className="text-sm whitespace-pre-line text-ink-2">{m.body}</p>}</div>{m.due_date && <span className="shrink-0 text-sm text-ink-2">{t('due', { date: date(m.due_date) })}</span>}</li>)}</ol></section>}
    <section aria-labelledby="docs"><h2 id="docs" className="mb-2 text-lg">{t('room_docs')}</h2>{docs.length ? <ul className="card divide-y divide-line">{docs.map((e) => { const I = ICON[e.kind], u = web(e.url), pic = e.mime?.startsWith('image/') || e.mime === 'application/pdf' || e.kind === 'agreement'; return <li key={e.id} data-item={e.id} className="flex flex-wrap items-center gap-3 px-4 py-3"><I aria-hidden className="size-5 shrink-0 text-ink-2" /><div className="min-w-40 flex-1"><p className="break-words">{e.title}</p>{(e.body || u) && <p className="text-sm break-words text-ink-2">{e.body ?? u?.host}</p>}</div>
      {e.kind === 'link' ? u && <a data-action="sign.room-page.link" href={u.href} target="_blank" rel="noopener noreferrer nofollow" className="inline-flex h-10 items-center rounded-md border border-line-strong px-4 text-sm font-medium hover:bg-hover">{t('open')}</a> : (pic || e.document) && <Button data-action="sign.room-page.press" className="h-10 px-4" onClick={() => setOpen(e)}>{t('open')}</Button>}{e.file_url && r.room.allow_download && <a data-action="sign.room-page.open-api" aria-label={`${t('download')}: ${e.title}`} href={`/api/v1/public/rooms/${token}/${e.file_url}?download=1`} className="grid size-10 place-items-center rounded-md hover:bg-hover"><Download className="size-5" /></a>}</li> })}</ul> : <p className="text-ink-2">{t('room_empty')}</p>}</section>
    <Talk token={token} list={r.comments ?? []} onPost={(c) => qc.setQueryData<Room>(key, (o) => o && { ...o, comments: [...(o.comments ?? []), c] })} /></main>
    {open && <Viewer token={token} e={open} onClose={() => setOpen(null)} />}</Shell>
}
function Lock({ token, name, onOpen }: { token: string; name: string; onOpen: (r: Room) => void }) {
  const { t, problem } = useWords(), [p, setP] = useState(''), go = useMutation({ meta: { quiet: true }, mutationFn: () => api.post<Room>(`/public/rooms/${token}/unlock`, { password: p }), onSuccess: onOpen })
  return <Note icon={LockKeyhole} title={name}><p className="text-ink-2">{t('room_password_text')}</p><form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); if (p) go.mutate() }}>{go.error && <Alert>{problem(go.error)}</Alert>}<FormField label={t('room_password')}>{(x) => <Input data-action="sign.room-page.set-p" {...x} type="password" autoFocus className="h-11 text-base" value={p} onChange={(e) => setP(e.target.value)} />}</FormField><div><Big type="submit" variant="primary" disabled={!p} loading={go.isPending}>{t('open')}</Big></div></form></Note>
}
function Viewer({ token, e, onClose }: { token: string; e: Entry; onClose: () => void }) {
  const { t } = useWords(), box = useRef<HTMLDialogElement>(null), since = useRef(Date.now()), d = e.document
  useEffect(() => { const b = box.current; b?.showModal(); return () => { void api.post(`/public/rooms/${token}/view`, { entry_id: e.id, ms: Date.now() - since.current }).catch(() => {}); b?.close() } }, [e.id, token])
  const src = e.file_url && `/api/v1/public/rooms/${token}/${e.file_url}`, q: Quote | null = d ? ({ ...d.document, lines: d.lines } as unknown as Quote) : null
  return <dialog ref={box} aria-label={e.title} onCancel={onClose} onClose={onClose} className="m-auto h-dvh max-h-none w-full max-w-4xl flex-col overflow-hidden border-line bg-bg text-ink backdrop:bg-black/40 open:flex sm:h-[92dvh] sm:rounded-xl sm:border"><div className="flex shrink-0 items-center gap-3 border-b border-line bg-surface px-4 py-2"><h2 className="min-w-0 flex-1 truncate text-base">{e.title}</h2><Button data-action="sign.room-page.close" variant="ghost" size="icon" className="size-10" aria-label={t('close')} onClick={onClose}><X className="size-5" /></Button></div>
    <div className="min-h-0 flex-1 overflow-auto p-3 sm:p-6">{q ? <div className="card p-4 sm:p-6"><QuoteTable quote={q} words={{ item: t('q_item'), qty: t('q_qty'), price: t('q_price'), amount: t('q_amount'), total: t('q_total'), subtotal: t('q_subtotal'), tax: t('q_tax'), optional: t('q_optional') }} /></div> : src && (e.mime?.startsWith('image/') ? <img src={src} alt={e.title} className="mx-auto max-w-full" /> : <PdfView src={src} />)}</div></dialog>
}
function Talk({ token, list, onPost }: { token: string; list: Comment[]; onPost: (c: Comment) => void }) {
  const { t, date, problem } = useWords(), [body, setBody] = useState(''), [name, setName] = useState(''), go = useMutation({ meta: { quiet: true }, mutationFn: () => api.post<Comment>(`/public/rooms/${token}/comment`, { body: body.trim(), name: name.trim() }), onSuccess: (c) => { onPost(c); setBody('') } }), wrong = go.error instanceof ApiError || go.error
  return <section aria-labelledby="talk"><h2 id="talk" className="mb-2 text-lg">{t('room_talk')}</h2>{list.length > 0 && <ul className="mb-4 grid gap-3">{list.map((c) => <li key={c.id} className="card px-4 py-3"><p className="text-sm"><strong className="font-medium">{c.author}</strong> <span className="text-ink-2">{date(c.at, true)}</span></p><p className="mt-1 break-words whitespace-pre-line">{c.body}</p></li>)}</ul>}
    <form className="grid max-w-prose gap-3" onSubmit={(e) => { e.preventDefault(); if (body.trim() && name.trim()) go.mutate() }}><FormField label={t('comment')}>{(p) => <Textarea data-action="sign.room-page.body" {...p} rows={3} maxLength={5000} className="text-base" value={body} onChange={(e) => setBody(e.target.value)} />}</FormField><FormField label={t('name')}>{(p) => <Input data-action="sign.room-page.name" {...p} autoComplete="name" maxLength={200} className="h-11 text-base" value={name} onChange={(e) => setName(e.target.value)} />}</FormField>{wrong && <Alert>{problem(go.error)}</Alert>}<div><Big type="submit" disabled={!body.trim() || !name.trim()} loading={go.isPending}>{t('post')}</Big></div></form></section>
}
