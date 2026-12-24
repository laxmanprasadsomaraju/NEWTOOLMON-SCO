'use client'
import { KeyRound, MoreHorizontal, Pencil, Plus, Trash2, Users } from 'lucide-react'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import { useAction, useList, useMe, useMembers, type Member } from '@/lib/data'
import { useRows } from '@/lib/rows'
import { MultiSelect } from '@/components/filter-builder'
import { Avatar, Button, Confirm, Dialog, Empty, ErrorState, FormField, Input, Menu, Pill, Select, Skeleton, Textarea } from '@/components/ui'
import { MODULES, type Level } from './access'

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
const LEVEL: Record<Level, string> = { none: 'Not in this bundle', read: 'Can see', write: 'Can edit' }
const blank: Draft = { name: '', description: '', color: '#5b5bd6', grants: [], reach: 'assigned', company_ids: [], project_ids: [] }
const COLORS = ['#5b5bd6', '#0f7b6c', '#b4532a', '#a13d76', '#2f6fb0', '#8a6d1a']
/** Starting points for the jobs most service firms have. Nothing is created until someone saves one. */
const STARTERS: Draft[] = [
  { ...blank, name: 'Consultant', description: 'Works on the projects they are put on, and logs time there.', grants: ['work:write', 'time:write', 'projects:read', 'crm:read'] },
  { ...blank, name: 'Project lead', description: 'Runs their own projects, plans people and sees what they earn.', color: '#0f7b6c', grants: ['work:write', 'projects:write', 'resourcing:write', 'time:write', 'crm:read', 'finance:read'] },
  { ...blank, name: 'Account manager', description: 'Looks after their own clients, deals and quotes.', color: '#b4532a', grants: ['work:write', 'crm:write', 'projects:read', 'finance:write'] },
  { ...blank, name: 'Team lead', description: "Sees the work of everyone in their teams.", color: '#a13d76', reach: 'team', grants: ['work:write', 'projects:write', 'resourcing:write', 'time:write', 'crm:read'] },
  { ...blank, name: 'Bookkeeper', description: 'Invoices, bills and payments for every client.', color: '#2f6fb0', reach: 'all', grants: ['finance:write', 'crm:read', 'projects:read', 'time:read'] },
  { ...blank, name: 'Observer', description: 'Reads work and projects without changing them.', color: '#8a6d1a', reach: 'all', grants: ['work:read', 'crm:read', 'projects:read'] },
]
const level = (grants: string[], m: string): Level => (grants.includes(`${m}:write`) ? 'write' : grants.includes(`${m}:read`) ? 'read' : 'none')

export function Bundles() {
  const me = useMe().data, q = useBundles(), members = useMembers().data ?? [], teams = useList('teams', { limit: 500 }).data?.data ?? []
  const [edit, setEdit] = useState<{ id?: string; draft: Draft } | null>(null), [holders, setHolders] = useState<Bundle | null>(null), [gone, setGone] = useState<Bundle | null>(null)
  const del = useAction((id: string) => api.del(`/org/bundles/${id}`), ['bundles']), fallback = useAction((default_reach: string) => api.patch('/org', { default_reach }), ['me', 'members'])
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />
  if (!q.data) return <Skeleton className="h-64" />
  const used = new Set(q.data.map((b) => b.name.toLowerCase())), starters = STARTERS.filter((s) => !used.has(s.name.toLowerCase()))
  return <div className="grid gap-6">
    <div className="flex flex-wrap items-start gap-3"><p className="mr-auto min-w-64 max-w-prose flex-1 text-sm text-ink-2">A bundle is a set of permissions, plus which clients they cover. Give it to people or whole teams. Someone with several gets everything they add up to.</p><Button data-action="settings.bundles.new-bundle" variant="primary" icon={Plus} onClick={() => setEdit({ draft: blank })}>New bundle</Button></div>
    {!q.data.length ? <Empty icon={KeyRound} title="No bundles yet" body="Start from one of the common jobs below, or build your own." /> : <ul className="divide-y divide-line border-y border-line">{q.data.map((b) => {
      const people = members.filter((m) => b.user_ids.includes(m.user_id)), via = teams.filter((t) => b.team_ids.includes(t.id))
      return <li key={b.id} data-item={b.id} className="flex items-start gap-3 py-3"><span className="mt-1.5 size-3 shrink-0 rounded-full" style={{ background: b.color }} /><div className="min-w-0 flex-1"><p className="font-medium">{b.name}</p>{b.description && <p className="text-sm text-ink-2">{b.description}</p>}
        <p className="mt-1 flex flex-wrap gap-1.5">{MODULES.filter(([k]) => level(b.grants, k) !== 'none').map(([k, l]) => <Pill key={k}>{l}: {level(b.grants, k) === 'write' ? 'edit' : 'see'}</Pill>)}{b.reach && <Pill>{reachLabel(b.reach)}</Pill>}{[...b.companies, ...b.projects].slice(0, 4).map((x) => <Pill key={x.id}>{x.name}</Pill>)}{b.companies.length + b.projects.length > 4 && <Pill>and {b.companies.length + b.projects.length - 4} more</Pill>}</p>
        <p className="mt-1.5 flex flex-wrap items-center gap-2 text-sm text-ink-2">{people.length + via.length === 0 ? 'Nobody has it yet' : <><span className="flex -space-x-1.5">{people.slice(0, 6).map((m) => <Avatar key={m.user_id} name={m.name} src={m.avatar_url} color={m.color} size={22} className="ring-2 ring-surface" />)}</span>{[people.length && `${people.length} ${people.length === 1 ? 'person' : 'people'}`, ...via.map((t) => `team ${t.name}`)].filter(Boolean).join(', ')}</>}</p></div>
        <Button data-action="settings.bundles.assign" icon={Users} onClick={() => setHolders(b)}>Assign</Button><Menu align="end" trigger={<Button data-action="settings.bundles.options-for" size="icon" variant="ghost" icon={MoreHorizontal} aria-label={`Options for ${b.name}`} />} items={[{ act: 'settings.bundles.edit', label: 'Edit', icon: Pencil, onSelect: () => setEdit({ id: b.id, draft: b }) }, { act: 'settings.bundles.delete', label: 'Delete', icon: Trash2, danger: true, onSelect: () => setGone(b) }]} /></li> })}</ul>}
    {starters.length > 0 && <section><h2 className="mb-2 text-base">Common jobs</h2><div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">{starters.map((s) => <button data-action="settings.bundles.open-name" key={s.name} data-item={s.name} type="button" onClick={() => setEdit({ draft: s })} className="card p-3 text-left transition-colors hover:border-ink-3"><span className="flex items-center gap-2 font-medium"><span className="size-3 rounded-full" style={{ background: s.color }} />{s.name}</span><span className="mt-1 block text-sm text-ink-2">{s.description}</span></button>)}</div></section>}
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
    <fieldset><legend className="mb-1 text-sm font-medium">What they can do</legend><ul className="divide-y divide-line border-y border-line">{MODULES.map(([k, l]) => <li key={k} data-item={k} className="flex items-center gap-3 py-1.5"><span className="flex-1 text-sm">{l}</span><Select data-action="settings.bundles.grants" aria-label={l} className="h-8 w-44" value={level(d.grants, k)} options={(['none', 'read', 'write'] as Level[]).map((x) => ({ value: x, label: LEVEL[x] }))} onChange={(v) => v && set({ grants: [...d.grants.filter((g) => !g.startsWith(`${k}:`)), ...(v === 'none' ? [] : [`${k}:${v}`])] })} /></li>)}</ul></fieldset>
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
