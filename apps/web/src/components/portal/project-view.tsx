'use client'
/** One project as its client sees it. The team's preview renders this same component. */
import { CheckCircle2, Circle, Paperclip, Send, X } from 'lucide-react'
import Link from 'next/link'
import { useRef, useState, type ReactNode } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { useAction } from '@/lib/data'
import { kindInfo } from '@/lib/documents'
import { ago, cn, date, human, money, num, shortDate } from '@/lib/format'
import { embedFor } from '@/lib/embeds'
import { bytes, LinkCard, MediaGrid, type MediaFile } from '@/components/media'
import { Avatar, Button, Empty, IconButton, Meter, Pill, StatusPill, Textarea } from '@/components/ui'
import type { Doc, Message, ProjectView, Task } from './api'

/** Web addresses in plain text, without the full stop or bracket that follows them. */
const URLS = /https?:\/\/[^\s<>"']*[^\s<>"'.,;:!?)\]]/g
const linked = (text: string) => { const out: ReactNode[] = []; let at = 0; for (const m of text.matchAll(URLS)) { out.push(text.slice(at, m.index), <a key={m.index} href={m[0]} target="_blank" rel="noopener noreferrer nofollow" className="break-all underline">{m[0]}</a>); at = m.index + m[0].length } return [...out, text.slice(at)] }
const shown = (text: string) => [...new Set(text.match(URLS) ?? [])].filter((u) => embedFor(u)).slice(0, 3)
export function DocRow({ d, href }: { d: Doc; href?: string }) {
  const body = <><span className="min-w-0 flex-1"><span className="block truncate font-medium">{human(kindInfo(d.kind).one)} {d.number}</span><span className="block truncate text-sm text-ink-2">{d.title || date(d.issue_date)}{Number(d.balance) > 0 && d.due_date && !d.waiting && d.status !== 'accepted' && `, due ${shortDate(d.due_date)}`}</span></span><StatusPill status={d.status} /><span className="w-28 text-right tabular-nums">{money(d.total, d.currency)}</span></>
  const cls = 'flex min-h-14 items-center gap-3 px-4 py-2'; return <li>{href ? <Link href={href} className={cn(cls, 'hover:bg-hover')}>{body}</Link> : <div className={cls}>{body}</div>}</li>
}
function Tasks({ tasks }: { tasks: Task[] }) {
  const [all, setAll] = useState(false), done = tasks.filter((t) => t.done).length, shown = all ? tasks : tasks.filter((t) => !t.done), groups = [...new Set(shown.map((t) => t.group ?? ''))], today = new Date().toISOString().slice(0, 10)
  return <section><div className="mb-3 flex items-end gap-4"><div className="flex-1"><h2 className="text-lg">Tasks</h2><p className="text-sm text-ink-2">{done} of {tasks.length} done</p></div>{done > 0 && <Button variant="ghost" onClick={() => setAll(!all)}>{all ? 'Hide finished' : 'Show finished'}</Button>}</div><Meter value={done} max={Math.max(1, tasks.length)} label="Tasks done" />
    {!shown.length ? <p className="py-6 text-sm text-ink-2">{tasks.length ? 'Everything here is done.' : 'No tasks yet.'}</p> : groups.map((g) => <div key={g} className="mt-5">{g && <h3 className="mb-1 text-sm font-medium text-ink-2">{g}</h3>}<ul className="divide-y divide-line border-y border-line">{shown.filter((t) => (t.group ?? '') === g).map((t) => <li key={t.id} className="flex min-h-11 items-center gap-3 py-1.5">{t.done ? <CheckCircle2 className="size-4.5 shrink-0 text-ok" aria-label="Done" /> : <Circle className="size-4.5 shrink-0 text-ink-3" aria-label="Open" />}<span className={cn('min-w-0 flex-1', t.done && 'text-ink-2')}>{t.name}</span>{t.status && <Pill color={t.status.color} className="max-sm:hidden">{t.status.label}</Pill>}<span className={cn('min-w-16 shrink-0 text-right text-sm whitespace-nowrap text-ink-2', t.due && !t.done && t.due < today && 'text-danger')}>{shortDate(t.due)}</span></li>)}</ul></div>)}</section>
}
/** `team` is true on our side: then our own messages are the ones on the right. */
export function Conversation({ messages, send, upload, team, className }: { messages: Message[]; send?: (body: string, files: string[]) => Promise<unknown>; upload?: (f: File) => Promise<MediaFile>; team?: boolean; className?: string }) {
  const [text, setText] = useState(''), [files, setFiles] = useState<MediaFile[]>([]), [busy, setBusy] = useState(0), [over, setOver] = useState(false), input = useRef<HTMLInputElement>(null)
  const add = async (l: File[]) => { if (!upload) return; for (const f of l) { setBusy((n) => n + 1); try { const r = await upload(f); setFiles((x) => [...x, r]) } catch (e) { toast.error(`${f.name} was not uploaded`, { description: e instanceof Error ? e.message : undefined }) } finally { setBusy((n) => n - 1) } } }
  const go = useAction(async () => { await send!(text.trim(), files.map((f) => f.id)); setText(''); setFiles([]) }, []), ready = (!!text.trim() || files.length > 0) && !busy
  return <section className={className} aria-label="Messages"><h2 className="mb-3 text-lg">Messages</h2>{!messages.length && <p className="mb-4 text-sm text-ink-2">{team ? 'Nothing written yet. The client gets an email when you write.' : 'Ask a question or send a file. The team is told straight away.'}</p>}
    <ol className="grid grid-cols-[minmax(0,1fr)] gap-4">{messages.map((m) => { const mine = m.from_client !== !!team; return <li key={m.id} className={cn('flex gap-2.5', mine && 'flex-row-reverse')}><Avatar name={m.author?.name ?? '?'} src={m.author?.avatar_url} color={m.author?.color} size={28} /><div className={cn('min-w-0 max-w-[85%]', mine && 'text-right')}><p className="mb-1 text-xs text-ink-3">{m.author?.name ?? 'Someone who left'}, {ago(m.created_at)}</p>{m.body && <p className={cn('inline-block rounded-xl px-3 py-2 text-left break-words whitespace-pre-wrap', mine ? 'bg-accent-soft text-accent-ink' : 'bg-sunken')}>{linked(m.body)}</p>}{shown(m.body).map((u) => <div key={u} className="mt-2 text-left"><LinkCard href={u} /></div>)}{m.files.length > 0 && <MediaGrid files={m.files} className="mt-2 min-w-56 text-left" />}</div></li> })}</ol>
    {send && <form className={cn('mt-5 rounded-xl border border-line-strong bg-surface p-2', over && 'outline-2 outline-dashed outline-accent')} onSubmit={(e) => { e.preventDefault(); if (ready && !go.isPending) go.mutate(undefined) }} onDragOver={(e) => { e.preventDefault(); setOver(true) }} onDragLeave={() => setOver(false)} onDrop={(e) => { e.preventDefault(); setOver(false); void add([...e.dataTransfer.files]) }}>
      <Textarea aria-label="Your message" rows={3} className="border-0 shadow-none" placeholder="Write a message" value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && (e.metaKey || e.ctrlKey) && ready && !go.isPending) { e.preventDefault(); go.mutate(undefined) } }} onPaste={(e) => { if (e.clipboardData.files.length) { e.preventDefault(); void add([...e.clipboardData.files]) } }} />
      {files.length > 0 && <ul className="mb-2 flex flex-wrap gap-1.5">{files.map((f) => <li key={f.id} className="flex items-center gap-1 rounded-md bg-sunken py-0.5 pr-0.5 pl-2 text-sm"><span className="max-w-48 truncate">{f.name}</span><span className="text-xs text-ink-3">{bytes(f.size)}</span><IconButton label={`Remove ${f.name}`} icon={X} onClick={() => setFiles((l) => l.filter((x) => x.id !== f.id))} /></li>)}</ul>}
      <div className="flex items-center gap-2"><Button type="button" variant="ghost" icon={Paperclip} loading={busy > 0} onClick={() => input.current?.click()}>Attach files</Button><input ref={input} type="file" multiple hidden aria-label="Choose files" onChange={(e) => { if (e.target.files) void add([...e.target.files]); e.target.value = '' }} /><Button type="submit" variant="primary" icon={Send} className="ml-auto" disabled={!ready} loading={go.isPending}>Send</Button></div></form>}</section>
}
export function ProjectBody({ v, refresh, preview }: { v: ProjectView; refresh?: () => Promise<unknown>; preview?: boolean }) {
  const p = v.project, files = v.messages.flatMap((m) => m.files).reverse(), most = Math.max(1, ...v.time.map((t) => Number(t.hours))), talks = v.shares.includes('messages')
  const send = async (body: string, file_ids: string[]) => { await api.post(`/portal/projects/${p.id}/messages`, { body, file_ids }); await refresh?.() }, upload = (f: File) => { const d = new FormData(); d.set('file', f); return api.post<MediaFile>('/portal/files', d) }
  const nothing = !v.shares.includes('tasks') && !v.phases.length && !v.hours && !v.documents.length
  return <div className={cn('grid grid-cols-[minmax(0,1fr)] gap-10', talks && 'lg:grid-cols-[minmax(0,1fr)_minmax(320px,400px)]')}><div className="grid min-w-0 grid-cols-[minmax(0,1fr)] content-start gap-10">
    {v.shares.includes('tasks') && <Tasks tasks={v.tasks} />}
    {v.phases.length > 0 && <section><h2 className="mb-3 text-lg">Plan</h2><ol className="divide-y divide-line border-y border-line">{v.phases.map((x) => <li key={x.id} className="flex min-h-11 items-center gap-3"><span className="flex-1">{x.name}</span><span className="text-sm text-ink-2">{[x.start_date, x.due_date].filter(Boolean).map((d) => shortDate(d)).join(' to ')}</span></li>)}</ol></section>}
    {v.hours && <section><h2 className="mb-3 text-lg">Hours</h2><p className="text-2xl font-semibold tabular-nums">{num(v.hours.used, 1)}<span className="text-base font-normal text-ink-2">{v.hours.budget ? ` of ${num(v.hours.budget, 1)} hours used` : ' hours worked'}</span></p>{!!v.hours.budget && <div className="mt-2"><Meter value={Number(v.hours.used)} max={Number(v.hours.budget)} label="Hours used" /></div>}{v.time.length > 0 && <ul className="mt-4 grid gap-1.5">{v.time.slice(-12).map((t) => <li key={t.month} className="grid grid-cols-[72px_minmax(0,1fr)_56px] items-center gap-3 text-sm"><span className="text-ink-2">{date(`${t.month}-01`, 'MMM yyyy')}</span><span className="h-2 rounded-full bg-accent" style={{ width: `${(Number(t.hours) / most) * 100}%` }} /><span className="text-right tabular-nums">{num(t.hours, 1)}</span></li>)}</ul>}</section>}
    {v.documents.length > 0 && <section><h2 className="mb-3 text-lg">Quotes and invoices</h2><ul className="card divide-y divide-line">{v.documents.map((d) => <DocRow key={d.id} d={d} href={preview ? undefined : `/portal/documents/${d.id}`} />)}</ul></section>}
    {files.length > 0 && <section><h2 className="mb-3 text-lg">Files</h2><MediaGrid files={files} /></section>}
    {nothing && !talks && <Empty title="Nothing to show yet" body="The team hasn’t shared details of this project." />}
  </div>{talks && <Conversation messages={v.messages} send={preview ? undefined : send} upload={upload} className="lg:sticky lg:top-6 lg:self-start" />}</div>
}
