'use client'
import { KeyRound, MoreHorizontal, Pencil, Plus, Trash2, Users } from 'lucide-react'
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { api, qs, type Row } from '@/lib/api'
import { useAction, useList, useMe, useMembers, type Member } from '@/lib/data'
import { useRows } from '@/lib/rows'
import { MultiSelect } from '@/components/filter-builder'
import { Avatar, Button, Confirm, Dialog, Empty, ErrorState, FormField, Input, Menu, Pill, SearchInput, Select, Skeleton, Textarea } from '@/components/ui'
import { LEVEL, levelIn as level, MODULES, type Level } from './access'

export type Reach = 'assigned' | 'team' | 'all'
export type Bundle = { id: string; name: string; description: string | null; color: string; grants: string[]; reach: Reach | null; company_ids: string[]; project_ids: string[]; companies: Row[]; projects: Row[]; user_ids: string[]; team_ids: string[] }
type Draft = Pick<Bundle, 'name' | 'description' | 'color' | 'grants' | 'reach' | 'company_ids' | 'project_ids'>
export const useBundles = (on = true) => useRows<Bundle>(['bundles'], '/org/bundles', on)
export const REACH: { value: Reach; label: string; hint: string }[] = [
  { value: 'assigned', label: 'Their own clients and projects', hint: 'What they own, manage, are planned on or are a member of' },
  { value: 'team', label: "Their teams' clients and projects", hint: 'Theirs, plus those of everyone they share a team with' },
  { value: 'all', label: 'Every client and project', hint: 'No limit' },
]
export const reachLabel = (r?: string | null) => REACH.find((x) => x.value === r)?.label ?? 'Not set here'
const blank: Draft = { name: '', description: '', color: '#5b5bd6', grants: [], reach: 'assigned', company_ids: [], project_ids: [] }
const COLORS = ['#5b5bd6', '#0f7b6c', '#b4532a', '#a13d76', '#2f6fb0', '#8a6d1a']
/** Ready-made rights for the jobs most service firms have. Nothing is created until someone saves one. */
type Ready = { key: string; name: string; about: string; grants: string[]; reach: Reach; words: { reports_only: string[]; view: string[]; change: string[]; delete: string[] } }
const useReady = (q: string) => useQuery({ queryKey: ['bundle-templates', q], queryFn: () => api.get<{ data: Ready[] }>(`/bundle-templates${qs({ q })}`).then((r) => r.data), staleTime: Infinity, placeholderData: (x) => x })
const without = (a: string[], b: string[]) => a.filter((x) => !b.includes(x))

export function Bundles() {
  const me = useMe().data, q = useBundles(), members = useMembers().data ?? [], teams = useList('teams', { limit: 500 }).data?.data ?? []
  const [edit, setEdit] = useState<{ id?: string; draft: Draft } | null>(null), [holders, setHolders] = useState<Bundle | null>(null), [gone, setGone] = useState<Bundle | null>(null), [find, setFind] = useState(''), ready = useReady(find)
  const del = useAction((id: string) => api.del(`/org/bundles/${id}`), ['bundles']), fallback = useAction((default_reach: string) => api.patch('/org', { default_reach }), ['me', 'members'])
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />
  if (!q.data) return <Skeleton className="h-64" />
    return <div className="grid gap-6">
    <div className="flex flex-wrap items-start gap-3"><p className="mr-auto min-w-64 max-w-prose flex-1 text-sm text-ink-2">A bundle is a set of permissions, plus which clients they cover. Give it to people or whole teams. Someone with several gets everything they add up to.</p><Button data-action="settings.bundles.new-bundle" variant="primary" icon={Plus} onClick={() => setEdit({ draft: blank })}>New bundle</Button></div>
    {!q.data.length ? <Empty icon={KeyRound} title="No bundles yet" body="Start from one of the common jobs below, or build your own." /> : <ul className="divide-y divide-line border-y border-line">{q.data.map((b) => {
      const people = members.filter((m) => b.user_ids.includes(m.user_id)), via = teams.filter((t) => b.team_ids.includes(t.id))
      return <li key={b.id} data-item={b.id} className="flex items-start gap-3 py-3"><span className="mt-1.5 size-3 shrink-0 rounded-full" style={{ background: b.color }} /><div className="min-w-0 flex-1"><p className="font-medium">{b.name}</p>{b.description && <p className="text-sm text-ink-2">{b.description}</p>}
        <p className="mt-1 flex flex-wrap gap-1.5">{MODULES.filter(([k]) => level(b.grants, k) !== 'none').map(([k, l]) => <Pill key={k}>{l}: {LEVEL[level(b.grants, k)].toLowerCase()}</Pill>)}{b.reach && <Pill>{reachLabel(b.reach)}</Pill>}{[...b.companies, ...b.projects].slice(0, 4).map((x) => <Pill key={x.id}>{x.name}</Pill>)}{b.companies.length + b.projects.length > 4 && <Pill>and {b.companies.length + b.projects.length - 4} more</Pill>}</p>
        <p className="mt-1.5 flex flex-wrap items-center gap-2 text-sm text-ink-2">{people.length + via.length === 0 ? 'Nobody has it yet' : <><span className="flex -space-x-1.5">{people.slice(0, 6).map((m) => <Avatar key={m.user_id} name={m.name} src={m.avatar_url} color={m.color} size={22} className="ring-2 ring-surface" />)}</span>{[people.length && `${people.length} ${people.length === 1 ? 'person' : 'people'}`, ...via.map((t) => `team ${t.name}`)].filter(Boolean).join(', ')}</>}</p></div>
        <Button data-action="settings.bundles.assign" icon={Users} onClick={() => setHolders(b)}>Assign</Button><Menu align="end" trigger={<Button data-action="settings.bundles.options-for" size="icon" variant="ghost" icon={MoreHorizontal} aria-label={`Options for ${b.name}`} />} items={[{ act: 'settings.bundles.edit', label: 'Edit', icon: Pencil, onSelect: () => setEdit({ id: b.id, draft: b }) }, { act: 'settings.bundles.delete', label: 'Delete', icon: Trash2, danger: true, onSelect: () => setGone(b) }]} /></li> })}</ul>}
    <section><div className="mb-3 flex flex-wrap items-center gap-3"><h2 className="flex-1 text-base">Ready-made for common jobs</h2><SearchInput data-action="settings.bundles.search-ready" value={find} onChange={setFind} placeholder="Search by job or task" className="w-56" /></div>{ready.error ? <ErrorState error={ready.error} retry={() => ready.refetch()} /> : !ready.data ? <Skeleton className="h-40" /> : !ready.data.length ? <p className="text-sm text-ink-2">Nothing by that name.</p> : <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">{ready.data.map((s, i) => <li key={s.key} data-item={s.key}><button data-action="settings.bundles.open-name" data-value={s.key} type="button" onClick={() => setEdit({ draft: { ...blank, name: s.name, description: s.about, grants: s.grants, reach: s.reach, color: COLORS[i % COLORS.length]! } })} className="card flex h-full w-full flex-col p-3 text-left transition-colors hover:border-ink-3"><span className="block font-medium">{s.name}</span><span className="mt-0.5 mb-2 block text-sm text-ink-2">{s.about}</span><span className="grid gap-0.5 text-xs text-ink-2">{([['Only reports', s.words.reports_only], ['Sees', without(s.words.view, s.words.change)], ['Edits', without(s.words.change, s.words.delete)], ['Edits and deletes', s.words.delete]] as const).filter(([, l]) => l.length).map(([k, l]) => <span key={k}><span className="text-ink-3">{k}:</span> {l.join(', ')}</span>)}<span><span className="text-ink-3">Whose:</span> {reachLabel(s.reach)}</span></span></button></li>)}</ul>}</section>
    <section className="border-t border-line pt-5"><FormField label="Without a bundle that says so, people see" hint="Owners and admins always see everything. Choose the first option to start people with only their own clients.">{(p) => <Select data-action="settings.bundles.without-a-bundle-that-says-so" {...p} className="max-w-md" value={me?.org.default_reach ?? 'all'} options={REACH} onChange={(v) => v && fallback.mutate(v)} />}</FormField></section>
    {edit && <Editor key={edit.id ?? edit.draft.name} id={edit.id} start={edit.draft} onClose={() => setEdit(null)} onMade={(b) => { setEdit(null); if (!edit.id) setHolders(b) }} />}
    {holders && <Assign key={holders.id} bundle={holders} members={members} teams={teams} onClose={() => setHolders(null)} />}
    <Confirm data-action="settings.bundles.delete-2" open={!!gone} onOpenChange={() => setGone(null)} title={`Delete “${gone?.name}”?`} body="You can only delete a bundle nobody has." action="Delete bundle" loading={del.isPending} onConfirm={() => gone && del.mutate(gone.id, { onSettled: () => setGone(null) })} />
  </div>
}

function Editor({ id, start, onClose, onMade }: { id?: string; start: Draft; onClose: () => void; onMade: (b: Bundle) => void }) {
  const [d, setD] = useState<Draft>({ name: start.name, description: start.description, color: start.color, grants: start.grants, reach: start.reach, company_ids: start.company_ids, project_ids: start.project_ids }), set = (p: Partial<Draft>) => setD((x) => ({ ...x, ...p }))
  const companies = useList('companies', { limit: 500, sort: 'name' }).data?.data ?? [], projects = useList('projects', { limit: 500, sort: 'name' }).data?.data ?? []
  const save = useAction(() => { const body = { ...d, description: d.description ?? '' }; return id ? api.patch<Bundle>(`/org/bundles/${id}`, body) : api.post<Bundle>('/org/bundles', body) }, ['bundles', 'members'], true)
  return <Dialog data-action="settings.bundles.editor.edit" open onOpenChange={onClose} title={id ? `Edit ${start.name}` : 'New bundle'} footer={<><Button data-action="settings.bundles.cancel" onClick={onClose}>Cancel</Button><Button data-action="settings.bundles.save-changes" variant="primary" loading={save.isPending} disabled={!d.name.trim()} onClick={() => save.mutate(undefined, { onSuccess: onMade })}>{id ? 'Save changes' : 'Save and assign'}</Button></>}><div className="grid gap-4">
    {save.error && <p role="alert" className="text-sm text-danger">{save.error.message}</p>}
    <FormField label="Name">{(p) => <Input data-action="settings.bundles.name" {...p} autoFocus value={d.name} maxLength={80} onChange={(e) => set({ name: e.target.value })} placeholder="Consultant" />}</FormField>
    <FormField label="What it is for">{(p) => <Textarea data-action="settings.bundles.what-it-is-for" {...p} rows={2} maxLength={500} value={d.description ?? ''} onChange={(e) => set({ description: e.target.value })} />}</FormField>
    <div role="radiogroup" aria-label="Colour" className="flex gap-2">{COLORS.map((c) => <button data-action="settings.bundles.colour" key={c} data-item={c} type="button" role="radio" aria-checked={d.color === c} aria-label={`Colour ${c}`} onClick={() => set({ color: c })} className="size-7 rounded-full ring-offset-2 ring-offset-surface aria-checked:ring-2 aria-checked:ring-ink" style={{ background: c }} />)}</div>
    <fieldset><legend className="mb-1 text-sm font-medium">What they can do</legend><ul className="divide-y divide-line border-y border-line">{MODULES.map(([k, l]) => <li key={k} data-item={k} className="flex items-center gap-3 py-1.5"><span className="flex-1 text-sm">{l}</span><Select data-action="settings.bundles.grants" aria-label={l} className="h-8 w-44" value={level(d.grants, k)} options={(Object.keys(LEVEL) as Level[]).map((x) => ({ value: x, label: LEVEL[x] }))} onChange={(v) => v && set({ grants: [...d.grants.filter((g) => !g.startsWith(`${k}:`)), ...(v === 'none' ? [] : [`${k}:${v}`])] })} /></li>)}</ul></fieldset>
    <FormField label="Whose records they see" hint={REACH.find((r) => r.value === d.reach)?.hint ?? 'Another bundle or the default decides'}>{(p) => <Select data-action="settings.bundles.whose-records-they-see" {...p} value={d.reach ?? 'unset'} options={[...REACH, { value: 'unset', label: "Don't decide here" }]} onChange={(v) => v && set({ reach: v === 'unset' ? null : (v as Reach) })} />}</FormField>
    {d.reach !== 'all' && <><FormField label="Also these clients" hint="With all their projects, deals and documents">{(p) => <MultiSelect data-action="settings.bundles.clients" id={p.id} label="Clients" placeholder="Choose clients" value={d.company_ids} onChange={(company_ids) => set({ company_ids })} options={companies.map((c) => ({ value: c.id, label: c.name }))} />}</FormField>
      <FormField label="Also these projects">{(p) => <MultiSelect data-action="settings.bundles.projects" id={p.id} label="Projects" placeholder="Choose projects" value={d.project_ids} onChange={(project_ids) => set({ project_ids })} options={projects.map((c) => ({ value: c.id, label: c.name }))} />}</FormField></>}
  </div></Dialog>
}

function Assign({ bundle, members, teams, onClose }: { bundle: Bundle; members: Member[]; teams: Row[]; onClose: () => void }) {
  const [users, setUsers] = useState(bundle.user_ids), [groups, setGroups] = useState(bundle.team_ids), save = useAction(() => api.put(`/org/bundles/${bundle.id}/holders`, { user_ids: users, team_ids: groups }), ['bundles', 'members'], true)
  const losing = bundle.reach && bundle.reach !== 'all' && bundle.user_ids.some((u) => !users.includes(u))
  return <Dialog data-action="settings.bundles.who-has" open onOpenChange={onClose} title={`Who has ${bundle.name}`} footer={<><Button data-action="settings.bundles.assign.cancel" onClick={onClose}>Cancel</Button><Button data-action="settings.bundles.save" variant="primary" loading={save.isPending} onClick={() => save.mutate(undefined, { onSuccess: onClose })}>Save</Button></>}><div className="grid gap-4">
    {save.error && <p role="alert" className="text-sm text-danger">{save.error.message}</p>}
    <FormField label="People">{(p) => <MultiSelect data-action="settings.bundles.people" id={p.id} label="People" placeholder="Choose people" value={users} onChange={setUsers} options={members.filter((m) => m.active || users.includes(m.user_id)).map((m) => ({ value: m.user_id, label: m.name }))} />}</FormField>
    <FormField label="Teams" hint="Everyone in the team has it for as long as they are in the team">{(p) => <MultiSelect data-action="settings.bundles.teams" id={p.id} label="Teams" placeholder="Choose teams" value={groups} onChange={setGroups} options={teams.map((t) => ({ value: t.id, label: t.name }))} />}</FormField>
    {losing && <p role="status" className="text-sm text-ink-2">This bundle limits what people see. Anyone you take it from goes back to the default at the bottom of the page, unless another bundle limits them.</p>}
    <p className="text-sm text-ink-2">Admins and owners keep full access whatever bundles they have.</p></div></Dialog>
}
