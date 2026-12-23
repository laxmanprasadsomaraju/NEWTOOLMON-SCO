'use client'
/** Conversation on any object: updates, replies, reactions, assignment. */
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { BellOff, BellRing, Check, CircleCheckBig, CornerDownRight, MoreHorizontal, Pencil, Pin, PinOff, SmilePlus, Trash2, UserPlus } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api, qs } from '@/lib/api'
import { useMe, useMember, useMembers } from '@/lib/data'
import { ago, cn, date } from '@/lib/format'
import { mentionsIn, RichEditor, RichText, type JSONDoc } from '@/components/editor'
import { Avatar, Button, Confirm, Empty, ErrorState, IconButton, Menu, OptionList, Popover, Skeleton, Tip, UserAvatar } from '@/components/ui'

export type Update = { id: string; parent_id: string | null; body: JSONDoc; body_text: string; assigned_to: string | null; resolved_at: string | null; pinned: boolean; edited_at: string | null; created_by: string | null; author_name?: string; created_at: string; reactions: { emoji: string; user_ids: string[] }[] }
type Draft = { body: JSONDoc; body_text: string; mentions: string[]; parent_id?: string; assigned_to?: string | null }
const EMOJI = ['👍', '❤️', '🎉', '👀', '✅', '😄', '🙏', '🚀']
export async function uploadTo(object_type: string, object_id: string, file: File, column_key?: string): Promise<{ id: string; name: string; url: string } | null> {
  const f = new FormData(); f.set('object_type', object_type); f.set('object_id', object_id); if (column_key) f.set('column_key', column_key); f.set('file', file)
  try { const r = await api.post<{ id: string; name: string }>('/files', f); return { id: r.id, name: r.name ?? file.name, url: `/api/v1/files/${r.id}/content` } } catch (e) { toast.error(`${file.name} was not uploaded`, { description: e instanceof Error ? e.message : undefined }); return null }
}

export function UpdatesThread({ objectType, objectId, readOnly }: { objectType: string; objectId: string; readOnly?: boolean }) {
  const qc = useQueryClient(), key = ['updates', objectType, objectId], me = useMe().data?.user.id, [followed, setFollowed] = useState<boolean | null>(null)
  const q = useQuery({ queryKey: key, queryFn: () => api.get<{ data: Update[] }>(`/updates${qs({ object_type: objectType, object_id: objectId })}`).then((r) => r.data) })
  const reload = () => { void qc.invalidateQueries({ queryKey: key }); void qc.invalidateQueries({ queryKey: ['board'] }); void qc.invalidateQueries({ queryKey: ['item', objectId] }) }
  const post = useMutation({ mutationFn: (d: Draft) => api.post<Update>('/updates', { object_type: objectType, object_id: objectId, ...d }), onSuccess: reload })
  /** Patches the cached thread first; a failure refetches the truth. */
  const change = useMutation({ mutationFn: ({ run }: { id: string; local: Partial<Update> | null; run: () => Promise<unknown> }) => run(), onMutate: async ({ id, local }) => { await qc.cancelQueries({ queryKey: key }); qc.setQueryData<Update[]>(key, (l) => (local ? l?.map((u) => (u.id === id ? { ...u, ...local } : u)) : l?.filter((u) => u.id !== id && u.parent_id !== id))) }, onSettled: reload })
  const follow = useMutation({ mutationFn: (on: boolean) => api.put('/subscriptions', { object_type: objectType, object_id: objectId, on }), onSuccess: (_r, on) => { setFollowed(on); toast(on ? "You'll be notified about new updates" : "You won't be notified about new updates") } })
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />
  const all = q.data ?? [], byTime = (a: Update, b: Update) => a.created_at.localeCompare(b.created_at), tops = all.filter((u) => !u.parent_id).sort((a, b) => Number(b.pinned) - Number(a.pinned) || byTime(b, a)), upload = readOnly ? undefined : (f: File) => uploadTo(objectType, objectId, f)
  const props = { me, readOnly, upload, change: (id: string, local: Partial<Update> | null, run: () => Promise<unknown>) => change.mutate({ id, local, run }), reply: (d: Draft) => post.mutateAsync(d).then(() => {}) }
  return <section aria-label="Updates" className="grid gap-3">
    {!readOnly && <><Composer onPost={(d) => post.mutateAsync(d).then(() => {})} upload={upload} placeholder="Write an update, @ to mention someone" /><div className="-mt-1 flex justify-end">{([['Follow', BellRing, true], ['Mute', BellOff, false]] as const).map(([l, I, on]) => <Button key={l} size="xs" variant="ghost" icon={I} aria-pressed={followed === on} loading={follow.isPending && follow.variables === on} onClick={() => follow.mutate(on)}>{l}</Button>)}</div></>}
    {q.isPending ? <div className="grid gap-3"><Skeleton className="h-24" /><Skeleton className="h-24" /></div> : !tops.length ? <Empty title="No updates yet" body={readOnly ? undefined : 'Ask a question, share progress or record a decision here.'} className="py-8" /> : tops.map((u) => <Post key={u.id} u={u} replies={all.filter((r) => r.parent_id === u.id).sort(byTime)} {...props} />)}
  </section>
}

function Composer({ onPost, upload, placeholder, parent, initial, onCancel, submit = 'Post update', autoFocus }: { onPost: (d: Draft) => Promise<void>; upload?: (f: File) => Promise<{ name: string; url: string } | null>; placeholder: string; parent?: string; initial?: JSONDoc; onCancel?: () => void; submit?: string; autoFocus?: boolean }) {
  const [doc, setDoc] = useState<JSONDoc | null>(initial ?? null), [text, setText] = useState(initial ? ' ' : ''), [assign, setAssign] = useState<string | null>(null), [open, setOpen] = useState(!!initial || !!autoFocus), [busy, setBusy] = useState(false), members = useMembers().data
  const empty = !doc || (!text.trim() && !JSON.stringify(doc).includes('"mention"'))
  const send = async () => { if (empty || busy) return; setBusy(true); try { await onPost({ body: doc!, body_text: text.trim() || ' ', mentions: mentionsIn(doc), parent_id: parent, ...(assign ? { assigned_to: assign } : {}) }); setDoc(null); setText(''); setAssign(null); if (!initial) setOpen(false) } catch { /* the failure is already on screen; keep the draft */ } finally { setBusy(false) } }
  if (!open) return <button className="field text-left text-ink-3" onClick={() => setOpen(true)}>{placeholder}</button>
  return <div className="rounded-lg border border-line-strong bg-surface p-2 focus-within:border-accent"><RichEditor minimal autoFocus value={doc} onChange={(j, t) => { setDoc(j); setText(t) }} placeholder={placeholder} label={submit} onUpload={upload} onSubmit={() => void send()} />
    <div className="mt-2 flex items-center gap-2">{!parent && !initial && <Popover trigger={<Button size="xs" variant="ghost" icon={UserPlus}>{assign ? `Assigned to ${members?.find((m) => m.user_id === assign)?.name ?? 'someone'}` : 'Assign'}</Button>}><OptionList value={assign ? [assign] : []} onPick={(v) => setAssign(v === assign ? null : v)} options={(members ?? []).filter((m) => m.active).map((m) => ({ value: m.user_id, label: m.name, icon: <Avatar name={m.name} src={m.avatar_url} color={m.color} size={20} /> }))} /></Popover>}
      <div className="ml-auto flex gap-2"><Button variant="ghost" onClick={() => { setDoc(null); setText(''); setOpen(false); onCancel?.() }}>Cancel</Button><Button variant="primary" disabled={empty} loading={busy} onClick={() => void send()}>{submit}</Button></div></div></div>
}

type PostProps = { u: Update; replies?: Update[]; me?: string; readOnly?: boolean; upload?: (f: File) => Promise<{ name: string; url: string } | null>; change: (id: string, local: Partial<Update> | null, run: () => Promise<unknown>) => void; reply: (d: Draft) => Promise<void> }
function Post({ u, replies = [], me, readOnly, upload, change, reply }: PostProps) {
  const [edit, setEdit] = useState(false), [replying, setReplying] = useState(false), [ask, setAsk] = useState(false), [shut, setShut] = useState(true), members = useMembers().data, author = useMember(u.created_by), name = author?.name ?? u.author_name ?? 'Automation', mine = !!me && u.created_by === me, top = !u.parent_id
  const react = (emoji: string) => { if (!me) return; const cur = u.reactions ?? [], had = cur.find((r) => r.emoji === emoji), ids = had?.user_ids.includes(me) ? had.user_ids.filter((x) => x !== me) : [...(had?.user_ids ?? []), me]; change(u.id, { reactions: (had ? cur.map((r) => (r === had ? { ...r, user_ids: ids } : r)) : [...cur, { emoji, user_ids: ids }]).filter((r) => r.user_ids.length) }, () => api.put(`/updates/${u.id}/reactions/${encodeURIComponent(emoji)}`)) }
  const assign = (id: string | null) => change(u.id, { assigned_to: id }, () => api.patch(`/updates/${u.id}`, { assigned_to: id }))
  if (top && u.resolved_at && shut) return <button onClick={() => setShut(false)} className="flex items-center gap-2 rounded-lg border border-line px-3 py-2 text-left text-sm text-ink-2 hover:bg-hover"><Check className="size-4 shrink-0 text-ok" /><span className="shrink-0 font-medium">Resolved</span><span className="truncate text-ink-3">{name}: {u.body_text}</span></button>
  return <article className={cn(top && 'card p-3', top && u.pinned && 'border-accent')}>
    <header className="flex items-center gap-2"><Avatar name={name} src={author?.avatar_url} color={author?.color} size={top ? 28 : 22} /><span className="truncate text-sm font-semibold">{name}</span><Tip label={date(u.created_at, 'd MMM yyyy HH:mm')}><time dateTime={u.created_at} className="shrink-0 text-xs text-ink-3">{ago(u.created_at)}{u.edited_at && ', edited'}</time></Tip>{u.pinned && <Pin className="size-3.5 text-accent" aria-label="Pinned" />}
      {!readOnly && <div className="ml-auto flex items-center">{top && <IconButton label={u.resolved_at ? 'Reopen' : 'Resolve'} icon={CircleCheckBig} className={u.resolved_at ? 'text-ok' : ''} onClick={() => { setShut(true); change(u.id, { resolved_at: u.resolved_at ? null : new Date().toISOString() }, () => api.post(`/updates/${u.id}/resolve`)) }} />}
        <Menu align="end" trigger={<Button size="icon" variant="ghost" aria-label="More" icon={MoreHorizontal} />} items={[top && { label: u.pinned ? 'Unpin' : 'Pin to top', icon: u.pinned ? PinOff : Pin, onSelect: () => change(u.id, { pinned: !u.pinned }, () => api.post(`/updates/${u.id}/pin`)) }, top && { label: 'Assign to', icon: UserPlus, items: [...(u.assigned_to ? [{ label: 'Nobody', onSelect: () => assign(null) }, 'separator' as const] : []), ...(members ?? []).filter((m) => m.active).map((m) => ({ label: m.name, checked: m.user_id === u.assigned_to, onSelect: () => assign(m.user_id) }))] }, mine && { label: 'Edit', icon: Pencil, onSelect: () => setEdit(true) }, { label: 'Copy text', onSelect: () => void navigator.clipboard.writeText(u.body_text) }, mine && 'separator', mine && { label: 'Delete', icon: Trash2, danger: true, onSelect: () => setAsk(true) }]} /></div>}</header>
    <div className={top ? 'mt-2' : 'mt-1 pl-7.5'}>
      {edit ? <Composer initial={u.body} submit="Save" placeholder="" upload={upload} onCancel={() => setEdit(false)} onPost={async (d) => { change(u.id, { body: d.body, body_text: d.body_text, edited_at: new Date().toISOString() }, () => api.patch(`/updates/${u.id}`, { body: d.body, body_text: d.body_text, mentions: d.mentions })); setEdit(false) }} /> : <RichText value={u.body?.type ? u.body : u.body_text} />}
      {u.assigned_to && <div className="mt-2 inline-flex items-center gap-1.5 rounded-md bg-sunken px-2 py-1 text-xs text-ink-2">Assigned to <UserAvatar id={u.assigned_to} size={16} withName /></div>}
      <div className="mt-2 flex flex-wrap items-center gap-1">{(u.reactions ?? []).map((r) => <Tip key={r.emoji} label={r.user_ids.map((x) => members?.find((m) => m.user_id === x)?.name).filter(Boolean).join(', ') || 'Reaction'}><button disabled={readOnly} aria-pressed={!!me && r.user_ids.includes(me)} aria-label={`${r.emoji} ${r.user_ids.length}`} onClick={() => react(r.emoji)} className={cn('flex h-6 items-center gap-1 rounded-full border border-line px-2 text-xs', me && r.user_ids.includes(me) && 'border-accent bg-accent-soft')}>{r.emoji}<span>{r.user_ids.length}</span></button></Tip>)}
        {!readOnly && <><Popover className="w-auto" trigger={<button aria-label="Add reaction" className="grid size-6 place-items-center rounded-full text-ink-3 hover:bg-hover hover:text-ink"><SmilePlus className="size-4" /></button>}><div className="flex gap-0.5">{EMOJI.map((e) => <button key={e} aria-label={`React ${e}`} onClick={() => react(e)} className="grid size-8 place-items-center rounded-md text-lg hover:bg-hover">{e}</button>)}</div></Popover>{top && <Button size="xs" variant="ghost" icon={CornerDownRight} onClick={() => setReplying(true)}>Reply</Button>}</>}</div>
    </div>
    {(replies.length > 0 || replying) && <div className="mt-3 grid gap-3 border-l-2 border-line pl-3">{replies.map((r) => <Post key={r.id} u={r} me={me} readOnly={readOnly} upload={upload} change={change} reply={reply} />)}{replying && <Composer autoFocus parent={u.id} submit="Reply" placeholder="Write a reply" upload={upload} onCancel={() => setReplying(false)} onPost={async (d) => { await reply(d); setReplying(false) }} />}</div>}
    <Confirm open={ask} onOpenChange={setAsk} title="Delete this update?" body={replies.length ? 'Its replies are deleted too.' : 'This cannot be undone.'} action="Delete update" onConfirm={() => { setAsk(false); change(u.id, null, () => api.del(`/updates/${u.id}`)) }} />
  </article>
}
