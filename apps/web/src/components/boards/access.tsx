'use client'
/** Asking for access to something, answering those who ask, and inviting people from outside to a board. */
import { useQuery } from '@tanstack/react-query'
import { Copy, KeyRound, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError } from '@/lib/api'
import { useAction } from '@/lib/data'
import { ago } from '@/lib/format'
import { Avatar, Button, Empty, ErrorState, FormField, IconButton, Input, PageFrame, Pill, Select, Skeleton, Textarea } from '@/components/ui'

type Kind = 'board' | 'item' | 'project'
const hidden = (e: unknown) => e instanceof ApiError && (e.status === 404 || e.status === 403)
/** Shown where something can't be opened: it may be gone, or it may be closed to them. */
export function NoAccess({ error, kind, id, retry }: { error: unknown; kind: Kind; id: string; retry?: () => void }) {
  const [note, setNote] = useState(''), ask = useAction(() => api.post('/access-requests', { object_type: kind, object_id: id, note: note.trim() || undefined }))
  if (!hidden(error)) return <ErrorState error={error} retry={retry} />
  if (ask.isSuccess) return <Empty icon={KeyRound} title="Your request is on its way" body="If this exists, whoever runs it will answer. You'll get a notification." />
  return <Empty icon={KeyRound} title="You can't open this" body={`This ${kind === 'item' ? 'task' : kind} may have been removed, or it isn't shared with you.`} action={<form className="mx-auto grid w-full max-w-sm gap-2 text-left" onSubmit={(e) => { e.preventDefault(); ask.mutate(undefined) }}><Textarea data-action="boards.access.why" aria-label="Why you need it" rows={2} maxLength={1000} placeholder="Why you need it (optional)" value={note} onChange={(e) => setNote(e.target.value)} /><Button data-action="boards.access.ask" variant="primary" type="submit" loading={ask.isPending}>Ask for access</Button></form>} />
}

type Request = { id: string; user_id: string; name: string; email: string; color: string; avatar_url: string | null; role: string; object_type: Kind; title: string | null; note: string | null; status: 'open' | 'granted' | 'declined'; created_at: string; decided_at: string | null }
const KIND: Record<Kind, string> = { board: 'Board', item: 'Task', project: 'Project' }
export function AccessRequests() {
  const q = useQuery({ queryKey: ['access_requests'], queryFn: () => api.get<{ data: Request[] }>('/access-requests') }), open = q.data?.data.filter((r) => r.status === 'open') ?? [], old = q.data?.data.filter((r) => r.status !== 'open') ?? []
  return <PageFrame title="Requests for access" icon={KeyRound}>{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-40" /> : <div className="max-w-3xl">{open.length ? <ul className="grid gap-3">{open.map((r) => <Answer key={r.id} r={r} />)}</ul> : <Empty title="Nobody is waiting" body="When somebody asks to see a board, task or project you run, you answer here." />}
    {old.length > 0 && <section className="mt-8"><h2 className="mb-2 text-sm">Answered</h2><ul className="divide-y divide-line border-y border-line text-sm">{old.map((r) => <li key={r.id} data-item={r.id} className="flex items-center gap-3 py-2"><span className="min-w-0 flex-1 truncate">{r.name}, {r.title ?? 'something removed since'}</span><span className="text-ink-3">{ago(r.decided_at ?? r.created_at)}</span><Pill>{r.status === 'granted' ? 'Let in' : 'Declined'}</Pill></li>)}</ul></section>}</div>}</PageFrame>
}
function Answer({ r }: { r: Request }) {
  const guest = r.role === 'guest', [access, setAccess] = useState('editor'), [scope, setScope] = useState(r.object_type === 'item' ? 'assigned' : 'all'), say = useAction((grant: boolean) => api.post(`/access-requests/${r.id}/decide`, { grant, access, scope: guest ? scope : undefined }), ['access_requests'])
  return <li data-item={r.id} className="card grid gap-3 p-4"><div className="flex items-start gap-3"><Avatar name={r.name} src={r.avatar_url} color={r.color} size={32} /><div className="min-w-0 flex-1 text-sm"><p><span className="font-medium">{r.name}</span>{guest && <span className="text-ink-3"> from outside</span>} asks for access to <span className="font-medium">{r.title ?? 'something removed since'}</span></p><p className="text-ink-3">{KIND[r.object_type]}, {ago(r.created_at)}, {r.email}</p>{r.note && <p className="mt-2 whitespace-pre-wrap">{r.note}</p>}</div></div>
    <div className="flex flex-wrap items-center gap-2"><Select data-action="boards.access.may" aria-label="What they may do" className="w-40" value={access} options={[{ value: 'editor', label: 'Can change' }, { value: 'viewer', label: 'Can look' }]} onChange={(v) => v && setAccess(v)} />{guest && <Select data-action="boards.access.sees" aria-label="What they see" className="w-52" value={scope} options={SCOPES} onChange={(v) => v && setScope(v)} />}<span className="ml-auto flex gap-2"><Button data-action="boards.access.decline" loading={say.isPending && say.variables === false} onClick={() => say.mutate(false)}>Decline</Button><Button data-action="boards.access.let-in" variant="primary" loading={say.isPending && say.variables === true} onClick={() => say.mutate(true)}>Let them in</Button></span></div></li>
}
export const SCOPES = [{ value: 'assigned', label: 'Only their tasks', hint: 'What they are on, made or were tagged in' }, { value: 'all', label: 'The whole board' }]

type Waiting = { id: string; email: string; access: string; scope: string; expired: boolean }
/** In the share dialog: somebody without an account here, by their address. */
export function InviteOutside({ boardId, onChange }: { boardId: string; onChange: () => void }) {
  const q = useQuery({ queryKey: ['board-guests', boardId], queryFn: () => api.get<{ data: Waiting[] }>(`/boards/${boardId}/guests`).then((r) => r.data) }), [email, setEmail] = useState(''), [access, setAccess] = useState('editor'), [scope, setScope] = useState('assigned')
  const send = useAction(() => api.post<{ url?: string }>(`/boards/${boardId}/guests`, { email: email.trim(), access, scope }), ['board-guests', 'members'], true), drop = useAction((id: string) => api.del(`/boards/${boardId}/guests/${id}`), ['board-guests'])
  const copy = (u: string) => void navigator.clipboard.writeText(u).then(() => toast('Link copied'), () => toast.error('Copying was blocked by the browser'))
  return <section className="border-t border-line pt-4"><h3 className="text-sm">Someone from outside</h3><p className="pb-3 text-xs text-ink-3">A client, supplier or freelancer. They get an invitation by mail and see nothing else of your organisation.</p>
    <form className="grid gap-3 sm:grid-cols-2" onSubmit={(e) => { e.preventDefault(); send.mutate(undefined, { onSuccess: () => { setEmail(''); onChange() } }) }}><FormField label="Email" className="sm:col-span-2" error={send.error?.message}>{(p) => <Input data-action="boards.access.email" {...p} type="email" required value={email} onChange={(e) => setEmail(e.target.value)} />}</FormField><FormField label="They see">{(p) => <Select data-action="boards.access.scope" {...p} value={scope} options={SCOPES} onChange={(v) => v && setScope(v)} />}</FormField><FormField label="They can">{(p) => <Select data-action="boards.access.access" {...p} value={access} options={[{ value: 'editor', label: 'Change, comment, add files' }, { value: 'viewer', label: 'Only look' }]} onChange={(v) => v && setAccess(v)} />}</FormField><div className="flex gap-2 sm:col-span-2"><Button data-action="boards.access.invite" type="submit" variant="primary" loading={send.isPending} disabled={!email.trim()}>Send invitation</Button>{send.data?.url && <Button data-action="boards.access.copy-invitation" icon={Copy} onClick={() => copy(send.data!.url!)}>Copy its link</Button>}</div></form>
    {!!q.data?.length && <ul className="mt-3 grid gap-1">{q.data.map((w) => <li key={w.id} data-item={w.id} className="flex h-9 items-center gap-2 text-sm"><span className="min-w-0 flex-1 truncate">{w.email}<span className="text-xs text-ink-3"> · {w.expired ? 'invitation ran out' : 'invited'}, {w.scope === 'all' ? 'whole board' : 'only their tasks'}</span></span><IconButton data-action="boards.access.withdraw" label={`Withdraw the invitation of ${w.email}`} icon={Trash2} onClick={() => drop.mutate(w.id)} /></li>)}</ul>}</section>
}
