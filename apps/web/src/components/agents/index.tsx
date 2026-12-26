'use client'
import { Bot, Pencil, Plus, Trash2 } from 'lucide-react'
import { useQuery } from '@tanstack/react-query'
import { useRouter, useSearchParams } from 'next/navigation'
import { useState } from 'react'
import { api } from '@/lib/api'
import { useAction, useMe } from '@/lib/data'
import { ago, date, num } from '@/lib/format'
import type { Agent, Sees, Template } from '@/lib/agents'
import { Button, Confirm, Dialog, Empty, ErrorState, Select, Skeleton, Switch, TabPanel, Tabs } from '@/components/ui'
import { Panel } from '@/components/settings/parts'
import { Activity } from './activity'
import { Connect } from './connect'
import { EditorDialog, GalleryDialog } from './editor'
import { Face, InWords, Lacks, SeesList, State, useAgent, useAgents } from './parts'
import { Asked } from './requests'

/** The switch that stops an agent at once, wherever it is shown. */
export function OnOff({ a }: { a: Agent }) {
  const go = useAction((status: string) => api.patch<Agent>(`/agents/${a.id}`, { status }), ['agents']), over = a.status === 'ended' || a.status === 'expired'
  return <Switch data-action="agents.on-off" checked={a.status === 'active'} disabled={over || go.isPending} label={a.status === 'active' ? `Pause ${a.name}` : `Let ${a.name} work again`} onChange={(on) => go.mutate(on ? 'active' : 'paused')} />
}
export function Agents() {
  const me = useMe().data, admin = me?.role === 'owner' || me?.role === 'admin', router = useRouter(), at = useSearchParams().get('agent'), [who, setWho] = useState('mine'), all = who === 'all', q = useAgents(all, who === 'ended')
  const [step, setStep] = useState<'gallery' | { t: Template } | null>(null), [fresh, setFresh] = useState<string | null>(null), open = (id: string | null) => router.replace(id ? `/settings/agents?agent=${id}` : '/settings/agents')
  const rows = (q.data ?? []).filter((a) => who !== 'ended' || a.status === 'ended')
  return <><Panel title={all ? "Everyone's agents" : 'Your agents'} body="An agent is a helper with its own key: an assistant, a script or an automation of yours. It works for you within the limits you give it, never beyond what you may do yourself, and you can stop it at any time." actions={<><Select data-action="agents.list.show" aria-label="Show" className="w-40" value={who} options={[{ value: 'mine', label: 'Mine' }, ...(admin ? [{ value: 'all', label: "Everyone's" }] : []), { value: 'ended', label: 'Ended' }]} onChange={(v) => v && setWho(v)} /><Button data-action="agents.list.new" variant="primary" icon={Plus} onClick={() => setStep('gallery')}>New agent</Button></>}>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-40" /> : !rows.length ? <Empty icon={Bot} title={who === 'ended' ? 'None have ended' : 'No agents yet'} body={who === 'ended' ? undefined : 'Pick a ready-made job, connect it to your assistant, and watch what it does here.'} /> : <ul className="divide-y divide-line border-y border-line">{rows.map((a) => <li key={a.id} data-item={a.id} data-value={a.status} className="flex items-center gap-3 py-3"><Face color={a.color} /><button type="button" data-action="agents.list.open" onClick={() => open(a.id)} className="min-w-0 flex-1 text-left"><span className="flex flex-wrap items-center gap-2 font-medium">{a.name}<State a={a} /></span><span className="block text-sm text-ink-2">{all && `For ${a.user_name}. `}{a.today?.calls ? `${num(a.today.calls)} calls and ${num(a.today.changes)} changes today` : a.last_used_at ? `Last used ${ago(a.last_used_at)}` : 'Not used yet'}{a.waiting > 0 && `, ${a.waiting} waiting for an answer`}{a.expires_at && a.status !== 'ended' && `, ${a.status === 'expired' ? 'ran out' : 'ends'} ${date(a.expires_at)}`}</span></button><OnOff a={a} /></li>)}</ul>}</Panel>
    {step === 'gallery' && <GalleryDialog onClose={() => setStep(null)} onPick={(t) => setStep({ t })} />}{step && step !== 'gallery' && <EditorDialog template={step.t} onBack={() => setStep('gallery')} onClose={() => setStep(null)} onDone={(a) => { setStep(null); setFresh(a.id); open(a.id) }} />}
    {at && <Detail key={at} id={at} fresh={fresh === at} onClose={() => open(null)} />}</>
}
const Through = ({ id }: { id: string }) => { const q = useQuery({ queryKey: ['agents', 'sees', id], queryFn: () => api.get<{ sees: Sees; tools: number }>(`/agents/${id}/sees`) }); return q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-72" /> : <div className="grid gap-3"><p className="text-sm text-ink-2">This is what it finds right now, with its limits and your access together. It can use {q.data.tools} tools.</p><SeesList sees={q.data.sees} /></div> }
function Detail({ id, fresh, onClose }: { id: string; fresh: boolean; onClose: () => void }) {
  const q = useAgent(id), a = q.data, me = useMe().data, [tab, setTab] = useState(fresh ? 'connect' : 'limits'), [edit, setEdit] = useState(false), [gone, setGone] = useState(false), end = useAction(() => api.del(`/agents/${id}`), ['agents', 'agent-requests'])
  if (edit && a) return <EditorDialog agent={a} onClose={() => setEdit(false)} onDone={() => setEdit(false)} />
  const mine = a?.user_id === me?.user.id, over = a?.status === 'ended', where = a ? [...a.companies, ...a.projects, ...a.boards] : []
  return <Dialog data-action="agents.detail" open onOpenChange={onClose} size="lg" title={a?.name ?? 'Agent'} footer={a && !over && <>{!a.assistant && <Button data-action="agents.detail.end" variant="ghost" icon={Trash2} className="mr-auto text-danger" onClick={() => setGone(true)}>End it for good</Button>}<Button data-action="agents.detail.change" icon={Pencil} onClick={() => setEdit(true)}>Change</Button></>}>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !a ? <Skeleton className="h-96" /> : <div className="grid grid-cols-[minmax(0,1fr)] gap-4"><div className="flex flex-wrap items-center gap-3 text-sm"><Face color={a.color} size={22} /><State a={a} /><span className="text-ink-2">works for {mine ? 'you' : a.user_name}</span><span className="ml-auto flex items-center gap-2"><span aria-hidden>{a.status === 'active' ? 'On' : 'Off'}</span><OnOff a={a} /></span></div>{a.description && <p className="text-sm">{a.description}</p>}
      <Tabs data-action="agents.detail.tabs" value={tab} onChange={setTab} tabs={[{ value: 'limits', label: 'What it may do' }, { value: 'sees', label: 'What it sees' }, { value: 'activity', label: 'What it did' }, { value: 'asked', label: 'What it asked' }, ...(a.assistant ? [] : [{ value: 'connect', label: 'Connect' }])]}>
        <TabPanel value="limits" className="grid gap-4 pt-4"><InWords w={a.words} /><Lacks l={a.lacks} /><dl className="grid gap-x-3 gap-y-1 border-t border-line pt-3 text-sm sm:grid-cols-[8.5rem_minmax(0,1fr)]"><dt className="text-ink-3">Where</dt><dd>{where.length ? where.map((x) => x.name).join(', ') : a.rules.companies.length + a.rules.projects.length + a.rules.boards.length ? 'Chosen records you can’t open' : 'Everything its person can see'}</dd><dt className="text-ink-3">A day</dt><dd>{a.rules.daily_calls === null ? 'Any number of' : num(a.rules.daily_calls)} calls, {a.rules.daily_changes === null ? 'any number of' : num(a.rules.daily_changes)} changed records</dd><dt className="text-ink-3">Asks</dt><dd>{a.approver_name ?? (mine ? 'you' : a.user_name)}</dd><dt className="text-ink-3">Ends</dt><dd>{a.expires_at ? date(a.expires_at) : 'When somebody ends it'}</dd></dl></TabPanel>
        <TabPanel value="sees" className="pt-4">{over ? <p className="text-sm text-ink-2">It has ended and sees nothing.</p> : <Through id={id} />}</TabPanel><TabPanel value="activity" className="pt-4"><Activity id={id} /></TabPanel><TabPanel value="asked" className="pt-4"><Asked id={id} /></TabPanel>{!a.assistant && <TabPanel value="connect" className="pt-4"><Connect a={a} fresh={fresh} /></TabPanel>}</Tabs></div>}
    <Confirm data-action="agents.detail.end-confirm" open={gone} onOpenChange={setGone} title={`End ${a?.name ?? 'this agent'}?`} body="Its key stops working, and so does everything it set up. What it did stays in the history. This can't be undone; pausing can." action="End it" loading={end.isPending} onConfirm={() => end.mutate(undefined, { onSuccess: () => { setGone(false); onClose() } })} />
  </Dialog>
}
