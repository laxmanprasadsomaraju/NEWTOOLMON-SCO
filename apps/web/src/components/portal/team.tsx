'use client'
/** Our side of the client portal: what is shared, with whom, and the conversation. */
import { useQuery } from '@tanstack/react-query'
import { Eye, MoreHorizontal, UserPlus, X } from 'lucide-react'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import { useAction, useList, useMe } from '@/lib/data'
import { ago } from '@/lib/format'
import type { MediaFile } from '@/components/media'
import { MultiSelect } from '@/components/filter-builder'
import { CopyField } from '@/components/settings/invite-dialog'
import { Avatar, Button, Confirm, Dialog, Drawer, Empty, ErrorState, FormField, IconButton, Input, Menu, Pill, Skeleton, Switch } from '@/components/ui'
import type { ProjectView, Seat, Settings, Shares } from './api'
import { Conversation, ProjectBody } from './project-view'

const PARTS: { key: Shares[number]; label: string; hint: string }[] = [
  { key: 'tasks', label: 'Tasks', hint: 'Names, status and dates from the project’s board. Never people, notes or other columns.' }, { key: 'messages', label: 'Messages and files', hint: 'A conversation with the client, separate from your own discussion' },
  { key: 'budget', label: 'Hours against budget', hint: 'Billable hours used and the hours agreed. Never prices or costs.' }, { key: 'time', label: 'Hours per month', hint: 'Totals only, without who worked them' },
]
export function ClientTab({ project, canEdit }: { project: Row; canEdit: boolean }) {
  const id = project.id, q = useQuery({ queryKey: ['projects', id, 'portal'], queryFn: () => api.get<Settings>(`/projects/${id}/portal`) }), me = useMe().data, manages = ['owner', 'admin', 'manager'].includes(me?.role ?? ''), [look, setLook] = useState(false)
  const set = useAction((shares: Shares | null) => api.put(`/projects/${id}/portal`, { shares }), ['projects']), s = q.data
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!s) return <Skeleton className="h-72" />
  if (!s.company_id) return <Empty title="This project has no client" body="Choose one under Overview, then you can share the project with them." />
  const send = async (body: string, file_ids: string[]) => { await api.post(`/projects/${id}/portal/messages`, { body, file_ids }); await q.refetch() }, upload = async (f: File): Promise<MediaFile> => { const d = new FormData(); d.set('file', f); const r = await api.post<Row>('/files', d); return { id: r.id, name: r.name, mime: r.mime, size: r.size, url: `/api/v1/files/${r.id}/content` } }
  const messages = s.messages.map((m) => ({ ...m, files: m.files.map((f) => ({ ...f, url: `/api/v1/files/${f.id}/content` })) }))
  return <div className="grid gap-10 lg:grid-cols-[minmax(0,1fr)_minmax(320px,400px)]"><div className="grid content-start gap-8">
    <section><div className="flex items-center gap-4"><div className="flex-1"><h2 className="text-base">Share with {project._labels?.company_id ?? 'the client'}</h2><p className="text-sm text-ink-2">{s.shares ? 'They see the name, dates, phases and what you turn on here.' : 'Nothing is visible to them now.'}</p></div>{s.shares && canEdit && <Button icon={Eye} onClick={() => setLook(true)}>See what they see</Button>}<Switch label="Share this project with the client" checked={!!s.shares} disabled={!canEdit || set.isPending} onChange={(on) => set.mutate(on ? ['tasks', 'messages'] : null)} /></div>
      {s.shares && <ul className="mt-3 divide-y divide-line border-y border-line">{PARTS.map((p) => <li key={p.key} className="flex items-center gap-4 py-2.5"><div className="flex-1"><p className="text-sm font-medium">{p.label}</p><p className="text-sm text-ink-2">{p.hint}</p></div><Switch label={p.label} checked={s.shares!.includes(p.key)} disabled={!canEdit || set.isPending} onChange={(on) => set.mutate(on ? [...s.shares!, p.key] : s.shares!.filter((x) => x !== p.key))} /></li>)}</ul>}</section>
    <PortalPeople company={s.company_id} name={project._labels?.company_id} canEdit={manages} only={id} />
    <p className="text-sm text-ink-2">To keep a single task to yourselves, open it on the board and choose Hide from client.</p></div>
    {s.shares?.includes('messages') && <Conversation team messages={messages} send={send} upload={upload} />}
    {look && <Preview id={id} onClose={() => setLook(false)} />}</div>
}
function Preview({ id, onClose }: { id: string; onClose: () => void }) {
  const q = useQuery({ queryKey: ['projects', id, 'portal', 'preview'], queryFn: () => api.get<ProjectView>(`/projects/${id}/portal/preview`), staleTime: 0 })
  return <Drawer open onOpenChange={onClose} title="What the client sees" width="w-[min(1080px,100vw)]"><header className="flex items-center gap-3 border-b border-line px-6 py-3"><p className="flex-1 text-sm text-ink-2">What the client sees</p><IconButton label="Close" icon={X} onClick={onClose} /></header><div className="min-h-0 flex-1 overflow-y-auto px-6 py-6">{q.error ? <ErrorState error={q.error} /> : !q.data ? <Skeleton className="h-96" /> : <><h1 className="mb-6 text-2xl">{q.data.project.name}</h1><ProjectBody v={{ ...q.data, messages: q.data.messages.map((m) => ({ ...m, files: m.files.map((f) => ({ ...f, url: `/api/v1/files/${f.id}/content` })) })) }} preview /></>}</div></Drawer>
}
type Waiting = { id: string; email: string; created_at: string; expired: boolean }
export function PortalPeople({ company, name, canEdit, only }: { company: string; name?: string; canEdit: boolean; only?: string }) {
  const q = useQuery({ queryKey: ['companies', company, 'portal'], queryFn: () => api.get<{ data: Seat[]; waiting: Waiting[] }>(`/companies/${company}/portal/people`) }), [edit, setEdit] = useState<Seat | 'new' | null>(null), [gone, setGone] = useState<Seat | null>(null)
  const del = useAction((u: string) => api.del(`/companies/${company}/portal/people/${u}`), ['companies', 'projects']), revoke = useAction((i: string) => api.del(`/companies/${company}/portal/invites/${i}`), ['companies']), rows = (q.data?.data ?? []).filter((s) => !only || !s.project_ids || s.project_ids.includes(only))
  return <section><div className="mb-2 flex items-center gap-3"><h2 className="flex-1 text-base">People with a client login</h2>{canEdit && <Button icon={UserPlus} onClick={() => setEdit('new')}>Invite</Button>}</div>{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-20" /> : <ul className="divide-y divide-line border-y border-line">
    {rows.map((s) => <li key={s.user_id} className="flex items-center gap-3 py-2.5"><Avatar name={s.name} src={s.avatar_url} color={s.color} size={30} /><div className="min-w-0 flex-1"><p className="truncate text-sm font-medium">{s.name}</p><p className="truncate text-sm text-ink-2">{s.email}{s.last_seen_at ? `, here ${ago(s.last_seen_at)}` : ', not signed in since joining'}</p></div>{s.project_ids && <Pill>{s.project_ids.length} {s.project_ids.length === 1 ? 'project' : 'projects'}</Pill>}{s.finance && <Pill className="max-sm:hidden">{s.decide ? 'Accepts quotes' : 'Sees invoices'}</Pill>}{canEdit && <Menu align="end" trigger={<Button size="icon" variant="ghost" icon={MoreHorizontal} aria-label={`Options for ${s.name}`} />} items={[{ label: 'Change access', onSelect: () => setEdit(s) }, { label: 'Remove access', danger: true, onSelect: () => setGone(s) }]} />}</li>)}
    {q.data.waiting.map((w) => <li key={w.id} className="flex items-center gap-3 py-2.5"><div className="min-w-0 flex-1"><p className="truncate text-sm font-medium">{w.email}</p><p className="text-sm text-ink-2">Invited {ago(w.created_at)}{w.expired && ', expired'}</p></div>{canEdit && <Button loading={revoke.isPending && revoke.variables === w.id} onClick={() => revoke.mutate(w.id)}>Withdraw</Button>}</li>)}
    {!rows.length && !q.data.waiting.length && <li className="py-4 text-sm text-ink-2">Nobody yet. Invite the people who follow this work{name && ` at ${name}`}; they never see other clients.</li>}</ul>}
    {edit && <SeatDialog company={company} seat={edit === 'new' ? null : edit} onClose={() => setEdit(null)} />}<Confirm open={!!gone} onOpenChange={() => setGone(null)} title={`Remove ${gone?.name}'s access?`} body="They stop seeing this client's projects and documents straight away. Their messages stay." action="Remove access" loading={del.isPending} onConfirm={() => gone && del.mutate(gone.user_id, { onSuccess: () => setGone(null) })} /></section>
}
function SeatDialog({ company, seat, onClose }: { company: string; seat: Seat | null; onClose: () => void }) {
  const [email, setEmail] = useState(''), [finance, setFinance] = useState(seat?.finance ?? false), [decide, setDecide] = useState(seat?.decide ?? false), [some, setSome] = useState(!!seat?.project_ids), [ids, setIds] = useState(seat?.project_ids ?? []), [url, setUrl] = useState<string | null>(null)
  const projects = useList('projects', { filter: { field: 'company_id', op: 'eq', value: company }, limit: 500, sort: 'name' }).data?.data ?? [], body = { finance, decide, project_ids: some ? ids : null }
  const save = useAction(() => (seat ? api.put<{ url?: string }>(`/companies/${company}/portal/people/${seat.user_id}`, body) : api.post<{ url?: string }>(`/companies/${company}/portal/people`, { email, ...body })), ['companies', 'projects'], true)
  return <Dialog open onOpenChange={onClose} title={seat ? `Access for ${seat.name}` : 'Invite a client'} footer={url ? <Button variant="primary" onClick={onClose}>Done</Button> : <><Button onClick={onClose}>Cancel</Button><Button variant="primary" loading={save.isPending} disabled={(!seat && !email.trim()) || (some && !ids.length)} onClick={() => save.mutate(undefined, { onSuccess: (r) => (r?.url ? setUrl(r.url) : onClose()) })}>{seat ? 'Save changes' : 'Send invitation'}</Button></>}>
    {url ? <div className="grid gap-2"><p className="text-sm">The invitation is on its way to {email}. You can also send the link yourself; it works once and expires after 14 days.</p><CopyField label="Invitation link" value={url} /></div> : <div className="grid gap-4">{save.error && <p role="alert" className="text-sm text-danger">{save.error.message}</p>}
      {!seat && <FormField label="Email address">{(p) => <Input {...p} type="email" autoFocus value={email} onChange={(e) => setEmail(e.target.value)} placeholder="ana@client.com" />}</FormField>}
      <div className="divide-y divide-line border-y border-line">{([['Sees quotes and invoices', 'The ones you have sent to this client', finance, (v: boolean) => { setFinance(v); if (!v) setDecide(false) }, false], ['Can accept quotes', 'Accepting is recorded with their name and the time', decide, setDecide, !finance], ['Only some projects', 'Otherwise every project you share with this client', some, setSome, false]] as const).map(([l, h, v, on, off]) => <div key={l} className="flex items-center gap-4 py-2.5"><div className="flex-1"><p className="text-sm font-medium">{l}</p><p className="text-sm text-ink-2">{h}</p></div><Switch label={l} checked={v} disabled={off} onChange={on} /></div>)}</div>
      {some && <FormField label="Projects">{(p) => <MultiSelect id={p.id} label="Projects" placeholder="Choose projects" value={ids} onChange={setIds} options={projects.map((x) => ({ value: x.id, label: x.name }))} />}</FormField>}</div>}</Dialog>
}
