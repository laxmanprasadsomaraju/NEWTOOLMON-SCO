'use client'
import { useInfiniteQuery } from '@tanstack/react-query'
import { ShieldCheck } from 'lucide-react'
import { useState } from 'react'
import { api, qs } from '@/lib/api'
import { useAction, useMembers } from '@/lib/data'
import { ago, date, human, num } from '@/lib/format'
import { ssoProblem } from '@/lib/sso'
import { Button, Checkbox, Empty, ErrorState, SearchInput, Select, Skeleton } from '@/components/ui'
import { Panel } from '../parts'
import { device } from '../security'
import { METHOD } from './access'
import { LogRules } from './rules'
import type { Overview } from '.'

type Entry = { id: number; at: string; actor_id: string | null; actor_name: string | null; source: string; action: string; object_type: string; ok: boolean; erased: boolean; redacted?: boolean; title: string | null; data: Record<string, unknown>; ip: string | null; agent: string | null; token: string | null }
const DAYS = [{ value: '1', label: 'Last 24 hours' }, { value: '7', label: 'Last 7 days' }, { value: '30', label: 'Last 30 days' }, { value: '90', label: 'Last 90 days' }]
const REASON: Record<string, string> = { network: 'from a network that is not allowed', password: 'wrong password', code: 'wrong code', rights: 'no right to do this' }
const THING: Record<string, string> = { sso_connection: 'the single sign-on connection', scim_token: 'the provisioning token', security_policy: 'the security rules', security_log: 'the security log', api_token: 'access token', share_link: 'public link', org: 'the organisation', saved_report: 'the report' }
const DID: Record<string, string> = { went_back: 'went back to an earlier version of', address_changed: 'changed the address of' }
/** One entry as a sentence. */
export function say(e: Entry) {
  const what = THING[e.object_type] ?? human(e.object_type).toLowerCase(), name = e.erased ? '(erased)' : e.redacted ? 'something private' : e.title, m = typeof e.data.method === 'string' ? METHOD[e.data.method] ?? e.data.method : null, why = typeof e.data.reason === 'string' ? REASON[e.data.reason] ?? ssoProblem(e.data.reason) ?? '' : ''
  if (e.action === 'signed_in') return `signed in${m ? ` with ${m}` : ''}`
  if (e.action === 'sign_in_failed') return `couldn't sign in${why ? `: ${why}` : ''}`
  if (e.action === 'sign_in_refused' || e.action === 'refused') return `was refused${why ? `: ${why}` : ''}${typeof e.data.tried === 'string' ? ` (${e.data.tried})` : ''}`
  if (e.action === 'virus_found') return `tried to upload ${typeof e.data.file === 'string' ? `“${e.data.file}”` : 'a file'} with a virus${typeof e.data.found === 'string' ? ` (${e.data.found})` : ''}`
  if (e.object_type === 'session') return human(e.action).toLowerCase()
  return `${DID[e.action] ?? human(e.action).toLowerCase()} ${what}${name ? ` ${name}` : ''}`
}
export function Log({ v }: { v: Overview }) {
  const [action, setAction] = useState<string | null>(null), [who, setWho] = useState<string | null>(null), [days, setDays] = useState<string | null>(null), [find, setFind] = useState(''), [bad, setBad] = useState(false), members = useMembers().data ?? []
  const f = { action, actor_id: who, ok: bad ? false : null, q: find.trim(), from: days && new Date(Math.floor(Date.now() / 60_000) * 60_000 - Number(days) * 86_400_000).toISOString() }, check = useAction(() => api.get<{ ok: boolean; entries: number; broken_at?: number; erased?: number }>('/org/audit-log/verify'), [])
  const q = useInfiniteQuery({ queryKey: ['security-log', action, who, days, find, bad], initialPageParam: undefined as number | undefined, queryFn: ({ pageParam }) => api.get<{ data: Entry[]; actions: string[] }>(`/org/audit-log${qs({ ...f, before: pageParam, limit: 100 })}`), getNextPageParam: (l) => (l.data.length < 100 ? undefined : l.data.at(-1)?.id), placeholderData: (p) => p }), rows = q.data?.pages.flatMap((p) => p.data) ?? []
  return <><Panel title="What happened" body="Sign-ins, failed attempts, and every change to access, tokens, links, exports and these settings. Each entry is sealed to the one before it, so a changed or missing one shows." actions={<><Button data-action="settings.protection.log.check" icon={ShieldCheck} loading={check.isPending} onClick={() => check.mutate(undefined)}>Check the log</Button>{(['csv', 'json'] as const).map((x) => <Button key={x} data-item={x} data-action="settings.protection.log.download" data-value={x} onClick={() => location.assign(`/api/v1/org/audit-log/export${qs({ ...f, format: x })}`)}>{x.toUpperCase()}</Button>)}</>}>
      {check.data && <p role="status" className={`mb-3 rounded-md px-3 py-2 text-sm ${check.data.ok ? 'bg-sunken text-ink' : 'bg-danger-soft text-danger'}`}>{check.data.ok ? `All ${num(check.data.entries)} entries are in place and unchanged.${check.data.erased ? ` The personal details of ${num(check.data.erased)} were erased on request.` : ''}` : `The log doesn't fit together from entry ${check.data.broken_at} on. Somebody may have changed the database by hand. Keep a copy and look into it.`}</p>}
      <div className="mb-3 flex flex-wrap items-center gap-2"><SearchInput data-action="settings.protection.log.find" value={find} onChange={setFind} placeholder="Name, email or IP address" className="w-52" /><Select data-action="settings.protection.log.action" aria-label="What happened" placeholder="Everything" clearable className="w-44" value={action} options={(q.data?.pages[0]?.actions ?? []).map((a) => ({ value: a, label: human(a) }))} onChange={setAction} /><Select data-action="settings.protection.log.person" aria-label="Person" placeholder="Anyone" clearable className="w-44" value={who} options={members.map((m) => ({ value: m.user_id, label: m.name }))} onChange={setWho} /><Select data-action="settings.protection.log.period" aria-label="Period" placeholder="Any time" clearable className="w-40" value={days} options={DAYS} onChange={setDays} /><label className="flex items-center gap-2 text-sm"><Checkbox data-action="settings.protection.log.only-refused" label="Only what was refused" checked={bad} onChange={setBad} />Only what was refused</label></div>
      {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : q.isPending ? <Skeleton className="h-80" /> : !rows.length ? <Empty title="Nothing matches" /> : <ul className="divide-y divide-line border-y border-line">{rows.map((e) => <li key={e.id} data-item={e.id} data-value={e.action} className="py-2 text-sm"><div className="flex flex-wrap items-baseline gap-x-2"><p className="min-w-0 flex-1 break-words"><span className="font-medium">{e.actor_name ?? (e.erased ? 'A removed person' : e.source === 'scim' ? 'Your directory' : e.source === 'sso' ? 'Your provider' : 'System')}</span> <span className={e.ok ? undefined : 'text-danger'}>{say(e)}</span></p><time dateTime={e.at} title={date(e.at, 'd MMM yyyy HH:mm:ss')} className="text-xs text-ink-3">{ago(e.at)}</time></div>{(e.ip || e.token) && <p className="text-xs text-ink-3">{[e.ip, e.agent && device(e.agent), e.token && `token ${e.token}`].filter(Boolean).join(', ')}</p>}{Object.keys(e.data).length > 0 && <details><summary data-action="settings.protection.log.details" className="w-fit text-xs text-ink-3">Details</summary><pre className="mt-1 max-h-60 overflow-auto rounded-md bg-sunken p-2 font-mono text-xs whitespace-pre-wrap">{JSON.stringify(e.data, null, 2)}</pre></details>}</li>)}</ul>}{q.hasNextPage && <Button data-action="settings.protection.log.show-older" className="mt-3" loading={q.isFetchingNextPage} onClick={() => q.fetchNextPage()}>Show older</Button>}</Panel>
    <LogRules key={v.policy.log_url} v={v} /></>
}
