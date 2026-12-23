'use client'
import { ChevronRight, Plus } from 'lucide-react'
import { usePathname, useRouter, useSearchParams } from 'next/navigation'
import { useState, type ReactNode } from 'react'
import type { Row } from '@/lib/api'
import { useCan } from '@/lib/data'
import { cn, shortDate } from '@/lib/format'
import { flatten, type Node } from '@/lib/tree'
import { RecordDialog } from '@/components/records'
import { Button, Empty, ErrorState, PageFrame, SearchInput, Select, Skeleton, StatusPill, Tabs, UserAvatar } from '@/components/ui'
import { GOAL_STATUS, useGoals, type GoalData } from './data'
import { GOAL_FORM, GoalDrawer } from './detail'
import { GoalBar } from './parts'
/** Keeps a goal when it or anything below it matches, so matches stay in context. */
const prune = (ns: Node<Row>[], ok: (r: Row) => boolean): Node<Row>[] => ns.flatMap((n) => { const children = prune(n.children, ok); return children.length || ok(n.row) ? [{ ...n, children }] : [] })
export function Goals() {
  const { data, ready, error, retry } = useGoals(), can = useCan()('work', true), sp = useSearchParams(), router = useRouter(), path = usePathname(), id = sp.get('goal'), view = sp.get('view') === 'align' ? 'align' : 'tree', [q, setQ] = useState(''), [status, setStatus] = useState<string | null>(null), [closed, setClosed] = useState<Set<string>>(new Set()), [add, setAdd] = useState(false)
  const go = (p: Record<string, string | null>) => { const n = new URLSearchParams(sp); for (const [k, v] of Object.entries(p)) if (v) n.set(k, v); else n.delete(k); router.replace(`${path}${n.size ? `?${n}` : ''}`, { scroll: false }) }, open = (g: string) => go({ goal: g })
  const tree = q || status ? prune(data.tree, (r) => (!status || r.status === status) && r.name.toLowerCase().includes(q.toLowerCase())) : data.tree
  return <PageFrame title="Goals" actions={can && <Button variant="primary" icon={Plus} onClick={() => setAdd(true)}>New goal</Button>} toolbar={<div className="flex flex-wrap items-center gap-2"><Tabs value={view} onChange={(v) => go({ view: v === 'tree' ? null : v })} tabs={[{ value: 'tree', label: 'List' }, { value: 'align', label: 'Alignment' }]} /><SearchInput value={q} onChange={setQ} placeholder="Search goals" className="w-48" /><Select aria-label="Status" className="h-8 w-36" clearable placeholder="Any status" value={status} options={GOAL_STATUS} onChange={setStatus} /></div>}>
    {error ? <ErrorState error={error} retry={retry} /> : !ready ? <div className="grid gap-2">{[0, 1, 2, 3].map((i) => <Skeleton key={i} className="h-12" />)}</div> : !data.goals.length ? <Empty title="Set the first goal" body="Say what you want to achieve, add results that prove it, and connect them to boards, deals or invoices so they update themselves." action={can && <Button variant="primary" icon={Plus} onClick={() => setAdd(true)}>New goal</Button>} /> : !tree.length ? <Empty title="No goals match" action={<Button onClick={() => { setQ(''); setStatus(null) }}>Clear filters</Button>} /> : view === 'align' ? <Align tree={tree} data={data} open={open} />
      : <ul className="divide-y divide-line border-y border-line">{flatten(tree, (x) => !!q || !!status || !closed.has(x)).map((n) => { const g = n.row, shut = closed.has(g.id) && !q && !status; return <li key={g.id} className="flex min-h-12 items-center gap-2 py-1.5 hover:bg-hover" style={{ paddingLeft: n.depth * 22 }}>{n.children.length ? <button aria-label={`${shut ? 'Show' : 'Hide'} supporting goals of ${g.name}`} aria-expanded={!shut} onClick={() => setClosed((s) => { const x = new Set(s); if (!x.delete(g.id)) x.add(g.id); return x })} className="grid size-6 shrink-0 place-items-center rounded text-ink-3 hover:bg-hover"><ChevronRight className={cn('size-4 transition-transform', !shut && 'rotate-90')} /></button> : <span className="w-6 shrink-0" />}<button onClick={() => open(g.id)} className="min-w-0 flex-1 text-left"><span className="block truncate font-medium">{g.name}</span><span className="text-xs text-ink-3">{[g._labels?.team_id, g.due_date && `due ${shortDate(g.due_date)}`, `${data.krs.get(g.id)?.length ?? 0} key results`].filter(Boolean).join(' · ')}</span></button><span className="max-sm:hidden"><UserAvatar id={g.owner_id} size={24} /></span><span className="max-md:hidden"><StatusPill status={g.status} /></span><GoalBar goal={g} value={data.progress(g.id)} className="w-28 pr-2 sm:w-48" /></li> })}</ul>}
    {id && ready && <GoalDrawer key={id} id={id} data={data} onOpen={open} onClose={() => go({ goal: null })} />}<RecordDialog resource="goals" fields={GOAL_FORM} defaults={{ status: 'on_track' }} open={add} onOpenChange={setAdd} onSaved={(r) => open(r.id)} /></PageFrame>
}
/** Top-level goals on the left, what supports them to the right. */
function Align({ tree, data, open }: { tree: Node<Row>[]; data: GoalData; open: (id: string) => void }) {
  const branch = (n: Node<Row>): ReactNode => <li key={n.row.id} className="flex items-center"><button onClick={() => open(n.row.id)} className="card w-60 shrink-0 p-3 text-left hover:border-line-strong"><span className="line-clamp-2 text-sm font-medium">{n.row.name}</span><span className="my-2 flex items-center gap-2"><StatusPill status={n.row.status} /><span className="ml-auto"><UserAvatar id={n.row.owner_id} size={20} /></span></span><GoalBar goal={n.row} value={data.progress(n.row.id)} /></button>{n.children.length > 0 && <><span aria-hidden className="h-px w-5 shrink-0 bg-line-strong" /><ul className="grid gap-3 border-l border-line-strong py-1 pl-5">{n.children.map(branch)}</ul></>}</li>
  return <div className="overflow-x-auto pb-4"><ul className="grid w-max gap-6">{tree.map(branch)}</ul></div>
}
