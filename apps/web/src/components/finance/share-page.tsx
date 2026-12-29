'use client'
import { useMutation } from '@tanstack/react-query'
import { Check, Download, Printer } from 'lucide-react'
import dynamic from 'next/dynamic'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError } from '@/lib/api'
import { fromRow, totals } from '@/lib/billing'
import { kindInfo } from '@/lib/documents'
import { ago, money } from '@/lib/format'
import { Button, Checkbox, FormField, Input, Spinner } from '@/components/ui'
import { saveFile } from './paper-preview'
import { DocumentPaper, type Paper } from './document-paper'
import { PayBox } from './pay-box'

const RichText = dynamic(() => import('@/components/editor').then((m) => m.RichText)), SharedBoard = dynamic(() => import('@/components/boards/shared-board').then((m) => m.SharedBoard)), SharedDashboard = dynamic(() => import('@/components/dashboards/shared-dashboard').then((m) => m.SharedDashboard))
type Shared = { object_type: 'document' | 'doc' | 'dashboard' | 'saved_report' | 'board'; access: 'view' | 'approve'; decided: boolean; org: { name: string; logo?: string; color?: string }; object: any } // eslint-disable-line @typescript-eslint/no-explicit-any

function Decision({ token, password, paper, ids, onDone }: { token: string; password?: string; paper: Paper; ids: string[] | null; onDone: (p: Paper) => void }) {
  const d = paper.document, one = kindInfo(d.kind).one; const [name, setName] = useState(paper.contact?.name ?? ''); const [no, setNo] = useState(false)
  const go = useMutation({ meta: { quiet: true }, mutationFn: (decision: 'accepted' | 'declined') => api.post<{ object: Paper }>(`/public/share/${token}/decision`, { decision, name: name.trim(), password, ...(decision === 'accepted' && ids && { line_ids: ids }) }), onSuccess: (r) => onDone(r.object) }); const err = go.error instanceof ApiError ? go.error : null
  const total = totals(paper.lines.map((l) => fromRow({ ...l, selected: l.optional ? (ids ?? []).includes(l.id) : true })), Number(d.discount_pct ?? 0)).total
  return <form className="no-print card mx-auto mt-6 max-w-[820px] p-5" onSubmit={(e) => { e.preventDefault(); if (!go.isPending) go.mutate(no ? 'declined' : 'accepted') }}><h2 className="text-base">{no ? `Decline this ${one}?` : `Accept this ${one} for ${money(total, d.currency)}`}</h2><p className="mt-1 text-sm text-ink-2">{no ? `${paper.org.name} will be told.` : 'Typing your name and accepting has the same effect as signing it.'}</p>{go.error && err?.field !== 'name' && <p role="alert" className="mt-3 rounded-md bg-danger-soft px-3 py-2 text-sm text-danger">{go.error.message}</p>}
    <div className="mt-3 flex flex-wrap items-end gap-2"><FormField label="Your full name" required className="min-w-56 flex-1" error={err?.field === 'name' ? err.message : undefined}>{(p) => <Input data-action="finance.share-page.your-full-name" {...p} autoComplete="name" value={name} onChange={(e) => setName(e.target.value)} />}</FormField><Button data-action="finance.share-page.go-back" type="button" size="md" variant="ghost" onClick={() => setNo(!no)}>{no ? 'Go back' : 'Decline'}</Button><Button data-action="finance.share-page.decline" type="submit" size="md" variant={no ? 'danger' : 'primary'} disabled={!name.trim()} loading={go.isPending}>{no ? `Decline ${one}` : `Accept ${one}`}</Button></div></form>
}
function SharedDocument({ s, token, password }: { s: Shared; token: string; password?: string }) {
  const [paper, setPaper] = useState<Paper>(() => ({ ...s.object, org: { ...s.org, ...s.object.org } })); const d = paper.document; const open = s.access === 'approve' && !s.decided && ['sent', 'viewed'].includes(d.status); const options = paper.lines.filter((l) => l.optional); const [ids, setIds] = useState<string[]>(options.filter((l) => l.selected).map((l) => l.id)); const [done, setDone] = useState(false)
  const view = open && options.length ? { ...paper, lines: paper.lines.map((l) => (l.optional ? { ...l, selected: ids.includes(l.id) } : l)) } : paper
  return <>{done && <p role="status" className="no-print mx-auto mb-4 flex max-w-[820px] items-center gap-2 rounded-lg bg-ok-soft px-4 py-3 text-sm"><Check className="size-4 text-ok" />{d.status === 'declined' ? `You declined this ${kindInfo(d.kind).one}.` : `Thank you. You accepted this ${kindInfo(d.kind).one}, and ${paper.org.name} has been told.`}</p>}
    {paper.pay && <PayBox pay={paper.pay} />}
    <DocumentPaper data={view} optional={open ? (l) => <label className="mt-1 flex w-fit items-center gap-2 rounded-md border border-[#cfcbbf] px-2 py-1 text-xs"><Checkbox data-action="finance.share-page.include" label={`Include ${l.name}`} checked={ids.includes(l.id)} onChange={(v) => setIds((x) => (v ? [...x, l.id] : x.filter((y) => y !== l.id)))} />Include this extra</label> : undefined} />
    {open && <Decision token={token} password={password} paper={paper} ids={options.length ? ids : null} onDone={(p) => { setPaper((o) => ({ ...p, org: { ...o.org, ...p.org } })); setDone(true) }} />}</>
}
/** What someone without an account sees behind a share link. */
export function SharePage({ token, embedded }: { token: string; /** Inside another website: no header, no way out. */ embedded?: boolean }) {
  const [password, setPassword] = useState(''); const open = useMutation({ meta: { quiet: true }, mutationFn: (p?: string) => api.post<Shared>(`/public/share/${token}`, { ...(p && { password: p }), ...(embedded && { embedded }) }) }); const file = useMutation({ mutationFn: () => saveFile(`/public/share/${token}/file`, password ? { password } : {}), onError: (e) => toast.error(e.message) }); useEffect(() => { open.mutate(undefined) }, [token]) // eslint-disable-line react-hooks/exhaustive-deps
  const err = open.error instanceof ApiError ? open.error : null; const locked = err?.field === 'password' || (open.isPending && !!password && !open.data); const s = open.data
  useEffect(() => { if (s) document.title = s.object.document?.number ?? s.object.document?.title ?? s.object.title ?? s.object.board?.name ?? s.object.dashboard?.name ?? 'Shared' }, [s])
  if (locked) return <main className="grid min-h-dvh place-items-center px-4"><form className="card w-full max-w-sm p-6" onSubmit={(e) => { e.preventDefault(); if (password) open.mutate(password) }}><h1 className="text-lg">Enter the password</h1><p className="mt-1 mb-4 text-sm text-ink-2">The person who shared this link has it.</p><FormField label="Password" error={password && err ? err.message : undefined}>{(p) => <Input data-action="finance.share-page.password" {...p} type="password" autoFocus autoComplete="off" value={password} onChange={(e) => setPassword(e.target.value)} />}</FormField><Button data-action="finance.share-page.open" type="submit" variant="primary" size="md" className="mt-4 w-full" disabled={!password} loading={open.isPending}>Open</Button></form></main>
  if (open.error) return <main className="grid min-h-dvh place-items-center px-4 text-center"><div><h1 className="text-lg">{err?.status === 404 ? 'This link no longer works' : 'This didn’t open'}</h1><p className="mt-1 text-sm text-ink-2">{err?.status === 404 ? 'It was turned off or has expired. Ask the sender for a new one.' : open.error.message}</p>{err?.status !== 404 && <Button data-action="finance.share-page.try-again" className="mt-4" onClick={() => open.mutate(password || undefined)}>Try again</Button>}</div></main>
  if (!s) return <main className="grid min-h-dvh place-items-center"><Spinner /></main>
  const wide = s.object_type === 'board' || s.object_type === 'dashboard' || s.object_type === 'saved_report'
  if (embedded && wide) return <main className="min-h-dvh bg-bg pb-4"><SharedDashboard content={s.object} token={token} /></main>
  return <main className="min-h-dvh bg-bg pb-12 print:bg-white print:pb-0"><header className="no-print mb-6 flex h-14 items-center gap-3 border-b border-line bg-surface px-4 sm:px-6"><span className="truncate font-semibold">{s.org.name}</span>{s.object_type === 'document' && <span className="ml-auto flex gap-2"><Button data-action="finance.share-page.print-or-save-as-pdf" variant="ghost" icon={Printer} onClick={() => window.print()}>Print</Button><Button data-action="finance.share-page.download" icon={Download} loading={file.isPending} onClick={() => file.mutate()}>Download PDF</Button></span>}</header>
    <div className={wide ? 'px-4 sm:px-6' : 'px-3 sm:px-6 print:p-0'}>{s.object_type === 'document' ? <SharedDocument s={s} token={token} password={password || undefined} /> : s.object_type === 'doc' ? <article className="mx-auto max-w-3xl"><h1 className="text-3xl">{s.object.title || 'Untitled'}</h1><p className="mt-1 mb-6 text-sm text-ink-3">Updated {ago(s.object.updated_at)}</p><RichText value={s.object.content} /></article> : s.object_type === 'board' ? <SharedBoard content={s.object} token={token} /> : <SharedDashboard content={s.object} token={token} />}</div></main>
}
