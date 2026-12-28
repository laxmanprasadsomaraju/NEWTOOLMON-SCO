'use client'
/** Cover: who takes what somebody has while they are away, or for good. */
import { Users } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import { useMe, useMembers } from '@/lib/data'
import { iso } from '@/lib/format'
import { shift } from '@/lib/planner'
import { RefPicker } from '@/components/records'
import { Rows, Section, useManages, useParam } from '@/components/business'
import { Avatar, Button, buttonClass, Dialog, Empty, ErrorState, FormField, Input, PageFrame, StatusPill, UserAvatar } from '@/components/ui'
import { coverUrl, range, useNeeds, type Short } from './lib'
import { Planning } from './planning'
import { PlanView } from './plan-view'

export function CoverPage() {
  const [plan] = useParam('plan'), [user] = useParam('user'), [off] = useParam('time_off')
  return plan ? <PlanView id={plan} /> : user || off ? <Planning key={`${user}${off}`} /> : <Overview />
}
function Overview() {
  const manages = useManages(), [start, setStart] = useState(false), needs = useNeeds(undefined, 60), q = useQuery({ queryKey: ['cover', 'list'], queryFn: () => api.get<{ data: Short[] }>('/cover') })
  const all = q.data?.data ?? [], live = all.filter((p) => ['proposed', 'planned', 'active'].includes(p.status)), old = all.filter((p) => !live.includes(p)), soon = needs.data?.data ?? []
  return <PageFrame title="Cover" icon={Users} actions={<Button data-action="cover.new" variant="primary" onClick={() => setStart(true)}>Plan cover</Button>}><div className="grid max-w-4xl gap-8">
    {soon.length > 0 && <Section title="Away soon, not covered yet"><ul className="card divide-y divide-line">{soon.map((n) => <li key={n.time_off_id} data-item={n.time_off_id} className="flex min-h-14 flex-wrap items-center gap-x-4 gap-y-2 px-3 py-2 text-sm"><span className="w-44"><UserAvatar id={n.user_id} withName /></span><span className="min-w-0 flex-1"><span className="block font-medium">{range(n.start_date, n.end_date)}{n.status === 'requested' && <span className="font-normal text-ink-2">, not approved yet</span>}</span><span className="block text-ink-2">{n.summary.text}{n.plan_id && ' still without cover'}</span></span><Link data-action="cover.plan-for" className={buttonClass({})} href={coverUrl({ user: n.user_id, time_off: n.time_off_id })}>Plan cover</Link></li>)}</ul></Section>}
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Rows /> : !all.length && !soon.length ? <Empty icon={Users} title="No cover planned" body={manages ? 'When somebody is away or leaves, give their tasks and booked hours to colleagues here. After an absence everything unfinished goes back by itself.' : 'Going away? Ask colleagues here to take your tasks and booked hours. What isn’t finished comes back to you by itself.'} action={<Button data-action="cover.first" onClick={() => setStart(true)}>Plan cover</Button>} /> : <>{live.length > 0 && <Section title="Now and coming up"><List rows={live} /></Section>}{old.length > 0 && <Section title="Earlier"><List rows={old} /></Section>}</>}
  </div>{start && <Start onClose={() => setStart(false)} />}</PageFrame>
}
const List = ({ rows }: { rows: Short[] }) => <ul className="card divide-y divide-line">{rows.map((p) => <li key={p.id} data-item={p.id}><Link data-action="cover.open" href={`/cover?plan=${p.id}`} className="flex min-h-14 flex-wrap items-center gap-x-4 gap-y-1 px-3 py-2 text-sm hover:bg-hover"><span className="w-44"><UserAvatar id={p.user.id} withName /></span><span className="min-w-0 flex-1"><span className="block font-medium">{p.for_good ? `For good, ${range(p.start_date, null)}` : range(p.start_date, p.end_date)}</span><span className="block text-ink-2">{p.pieces_count} {p.pieces_count === 1 ? 'thing' : 'things'}{p.hours > 0 && `, ${p.hours} booked hours`}</span></span><Faces l={p.people} /><StatusPill status={p.status} /></Link></li>)}</ul>
export const Faces = ({ l }: { l: Short['people'] }) => <span className="flex -space-x-1.5" title={l.map((x) => x.name).join(', ')}>{l.slice(0, 4).map((x) => <Avatar key={x.id} name={x.name} src={x.avatar_url} color={x.color} size={24} />)}{l.length > 4 && <span className="pl-2.5 text-xs text-ink-2">+{l.length - 4}</span>}</span>
function Start({ onClose }: { onClose: () => void }) {
  const me = useMe().data!, manages = useManages(), members = useMembers().data, router = useRouter(), today = iso(new Date()), [who, setWho] = useState<string | null>(manages ? null : me.user.id), [a, setA] = useState(today), [z, setZ] = useState(shift(today, 4)), [good, setGood] = useState(false)
  return <Dialog data-action="cover.start.dialog" open onOpenChange={onClose} title="Plan cover" description="First say who is away and when. Next you see everything they have in these days." footer={<><Button data-action="cover.start.cancel" onClick={onClose}>Cancel</Button><Button data-action="cover.start.next" variant="primary" disabled={!who || !members || (!good && z < a)} onClick={() => router.push(coverUrl({ user: who!, from: good ? undefined : a, to: good ? undefined : z, good }))}>Next</Button></>}>
    <div className="grid gap-4"><FormField label="Who is away">{(p) => <RefPicker data-action="cover.start.who" {...p} resource="users" value={who} onChange={(v) => setWho(v)} />}</FormField>
      <div role="radiogroup" aria-label="How long" className="grid gap-2 text-sm"><label className="flex items-center gap-2"><input type="radio" name="cover-how" data-action="cover.start.days" checked={!good} onChange={() => setGood(false)} />For some days, then everything unfinished comes back</label><label className="flex items-center gap-2"><input type="radio" name="cover-how" data-action="cover.start.good" checked={good} onChange={() => setGood(true)} />For good, because they leave or do something else</label></div>
      {!good && <div className="grid grid-cols-2 gap-3"><FormField label="First day">{(p) => <Input {...p} data-action="cover.start.from" type="date" value={a} onChange={(e) => { setA(e.target.value); if (z < e.target.value) setZ(e.target.value) }} />}</FormField><FormField label="Last day">{(p) => <Input {...p} data-action="cover.start.to" type="date" min={a} value={z} onChange={(e) => setZ(e.target.value)} />}</FormField></div>}</div></Dialog>
}
