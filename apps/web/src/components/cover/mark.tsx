'use client'
/** Small signs of cover, where people already are. */
import Link from 'next/link'
import { useQuery } from '@tanstack/react-query'
import { api, qs, type Row } from '@/lib/api'
import { useMe } from '@/lib/data'
import { cn, iso, shortDate } from '@/lib/format'
import { UserAvatar } from '@/components/ui'
import { Section } from '@/components/home/section'
import { coverUrl, first, range, useCovering, useNeeds, type Work } from './lib'

/** "For Ann until 12 Aug" on a task somebody does for a colleague. */
export function CoverMark({ item, plain }: { item: string; plain?: boolean }) {
  const c = useCovering().data?.tasks[item]; if (!c) return null; const text = c.active ? `For ${first(c.user.name)} until ${shortDate(c.until)}` : `For ${first(c.user.name)} from ${shortDate(c.from)}`
  return plain ? <span className="shrink-0 text-xs text-ink-2">{text}</span> : <span className="block text-xs text-ink-2">{text}</span>
}
/** What this absence leaves behind, while nobody has it. */
export function Uncovered({ off, user, until, status }: { off: string; user: string; until: string; status: string }) {
  const live = status !== 'rejected' && until >= iso(new Date()), n = useNeeds(undefined, 366, live).data?.data.find((x) => x.time_off_id === off); if (!live || !n) return null
  return <span className="flex flex-wrap items-center gap-x-2 text-sm max-sm:w-full"><span className="text-ink-2">{n.summary.text}, {n.plan_id ? 'partly covered' : 'no cover yet'}</span><Link data-action="cover.from-time-off" data-value={off} className="link" href={coverUrl({ user, time_off: off })}>Plan cover</Link></span>
}
/** While asking for days off: what falls into them. */
export function WorkThen({ v, row }: { v: Record<string, unknown>; row: Row | null }) {
  const me = useMe().data!, user = (v.user_id as string) || row?.user_id || me.user.id, a = v.start_date as string | undefined, z = v.end_date as string | undefined, ok = !!a && !!z && a <= z && z >= iso(new Date())
  const q = useQuery({ queryKey: ['cover', 'then', user, a, z, v.half_day], queryFn: () => api.get<Work>(`/cover/work${qs({ user_id: user, from: a, to: z, half_day: v.half_day ? true : undefined })}`), enabled: ok, meta: { quiet: true }, retry: false }), w = q.data; if (!ok || !w || !w.summary.text) return null
  return <p className="text-sm text-ink-2" data-item="cover">{w.summary.text} in these days, {w.covers.length ? 'partly covered' : 'no cover yet'}. {row ? <Link data-action="cover.from-dialog" className="link" href={coverUrl({ user, time_off: row.id })}>Plan cover</Link> : 'You can plan who takes them once this is saved.'}</p>
}
/** In the planner, under the name of somebody who is away with work nobody has. */
export function AwayMark({ user, from, to }: { user: string; from: string; to: string }) {
  const n = useNeeds(undefined, 60).data?.data.find((x) => x.user_id === user && x.start_date <= to && x.end_date >= from); if (!n) return null
  return <Link data-action="cover.from-planner" data-value={user} title={`${range(n.start_date, n.end_date)}: ${n.summary.text}`} className="block truncate text-xs text-warn hover:underline" href={coverUrl({ user, time_off: n.time_off_id })}>Away, plan cover</Link>
}
/** On Home: people who are away soon and whose work nobody has. Nothing at all when everything is covered. */
export function AwaySoon() {
  const q = useNeeds(undefined, 21), l = q.data?.data ?? []; if (!l.length) return null
  return <Section title="Away soon, not covered yet" href="/cover" more="Cover"><ul className="card divide-y divide-line">{l.slice(0, 5).map((n) => <li key={n.time_off_id} data-item={n.time_off_id}><Link data-action="cover.from-home" data-value={n.user_id} href={coverUrl({ user: n.user_id, time_off: n.time_off_id })} className={cn('flex min-h-11 flex-wrap items-center gap-x-3 gap-y-0.5 px-3 py-1.5 text-sm hover:bg-hover')}><UserAvatar id={n.user_id} withName /><span className="flex-1 text-ink-2">{n.summary.text}</span><span className="text-xs text-ink-2">{range(n.start_date, n.end_date)}</span></Link></li>)}</ul></Section>
}
