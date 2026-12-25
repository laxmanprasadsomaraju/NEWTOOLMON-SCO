'use client'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { Download } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { api, qs } from '@/lib/api'
import { download, toCsv } from '@/lib/csv'
import { useMembers } from '@/lib/data'
import { ago, date, iso } from '@/lib/format'
import { Button, Empty, ErrorState, Select, Skeleton } from '@/components/ui'
import { Panel } from '../parts'

type Opening = { day: string; last_at: string; times: number; object_type: 'dashboard' | 'saved_report'; object_id: string; title: string | null; user_id: string | null; name: string | null; source: keyof typeof FROM; through: string | null; link_id: string | null }
export const FROM = { user: 'In the app', token: 'With an access token', agent: 'Through an AI tool', link: 'Public link', embed: 'Embedded in a page' } as const
const DAYS = [{ value: '7', label: 'Last 7 days' }, { value: '30', label: 'Last 30 days' }, { value: '90', label: 'Last 90 days' }]
/** Who opened which dashboard or report, and from where. */
export function Opens() {
  const [source, setSource] = useState<string | null>(null), [who, setWho] = useState<string | null>(null), [days, setDays] = useState<string | null>('30'), members = useMembers().data ?? [], ask = { source, user_id: who, from: days && iso(new Date(Date.now() - Number(days) * 864e5)) }
  const q = useQuery({ queryKey: ['report-opens', ask], queryFn: () => api.get<{ data: Opening[] }>(`/report-opens${qs({ ...ask, limit: 200 })}`), placeholderData: keepPreviousData }), rows = q.data?.data ?? [], by = (o: Opening) => o.name ?? (o.link_id ? 'Someone outside' : 'A removed person'), what = (o: Opening) => o.title ?? (o.object_type === 'dashboard' ? 'A deleted dashboard' : 'A deleted report')
  const [busy, setBusy] = useState(false), file = async () => { setBusy(true); try { const all = (await api.get<{ data: Opening[] }>(`/report-opens${qs({ ...ask, limit: 5000 })}`)).data; download(`openings-${iso(new Date())}.csv`, toCsv([['day', 'Day'], ['what', 'Opened'], ['kind', 'Kind'], ['who', 'By'], ['from', 'From where'], ['through', 'Token'], ['times', 'Times'], ['last_at', 'Last']].map(([key, label]) => ({ key: key!, label: label! })), all.map((o) => ({ ...o, what: what(o), kind: o.object_type === 'dashboard' ? 'Dashboard' : 'Report', who: by(o), from: FROM[o.source] ?? o.source }))), 'text/csv') } finally { setBusy(false) } }
  return <Panel title="Opened dashboards and reports" body="One line per person, page and day. What was exported, shared or changed is in the log above." actions={<Button data-action="settings.protection.opens.download" icon={Download} loading={busy} onClick={() => void file()}>CSV</Button>}>
    <div className="mb-3 flex flex-wrap gap-2"><Select data-action="settings.protection.opens.source" aria-label="From where" placeholder="From anywhere" clearable className="w-48" value={source} options={Object.entries(FROM).map(([value, label]) => ({ value, label }))} onChange={setSource} /><Select data-action="settings.protection.opens.person" aria-label="Person" placeholder="Anyone" clearable className="w-44" value={who} options={members.map((m) => ({ value: m.user_id, label: m.name }))} onChange={setWho} /><Select data-action="settings.protection.opens.period" aria-label="Period" placeholder="Any time" clearable className="w-40" value={days} options={DAYS} onChange={setDays} /></div>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : q.isPending ? <Skeleton className="h-40" /> : !rows.length ? <Empty title="Nothing was opened" /> : <ul className="max-h-[560px] divide-y divide-line overflow-y-auto border-y border-line">{rows.map((o, i) => <li key={i} data-value={o.source} className="flex flex-wrap items-baseline gap-x-2 py-2 text-sm"><p className="min-w-0 flex-1 break-words"><span className="font-medium">{by(o)}</span> opened {o.title ? <Link data-action="settings.protection.opens.go" className="underline underline-offset-2" href={o.object_type === 'dashboard' ? `/dashboards/${o.object_id}` : `/reports/saved/${o.object_id}`}>{o.title}</Link> : what(o).toLowerCase()}{o.times > 1 && ` ${o.times} times`}</p><span className="text-xs text-ink-3">{FROM[o.source] ?? o.source}{o.through && `, ${o.through}`}</span><time dateTime={o.last_at} title={date(o.last_at, 'd MMM yyyy, HH:mm')} className="w-28 text-right text-xs text-ink-3">{ago(o.last_at)}</time></li>)}</ul>}</Panel>
}
