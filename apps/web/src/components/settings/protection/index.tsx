'use client'
import { useRouter, useSearchParams } from 'next/navigation'
import { useQuery } from '@tanstack/react-query'
import { Check, ChevronRight, CircleAlert } from 'lucide-react'
import { api } from '@/lib/api'
import { useMe } from '@/lib/data'
import { num } from '@/lib/format'
import { ErrorState, Skeleton, TabPanel, Tabs } from '@/components/ui'
import { Access } from './access'
import { Log } from './log'
import { Opens } from './opens'
import { Rules } from './rules'
import { SignIn } from './sign-in'

export type Who = 'anyone' | 'admins' | 'nobody'
export type Policy = { password_min: number; session_hours: number | null; idle_minutes: number | null; ip_ranges: string[]; tokens: Who; token_max_days: number | null; links: Who; guests: Who; exports: Who; stop_by: 'owners' | 'admins'; log_keep_days: number | null; log_url: string | null }
export type Overview = { policy: Policy; counts: Record<string, number> & { log: { entries: number; since: number; error: string | null } | null }; checklist: { id: string; ok: boolean; count: number }[]; your_ip: string; knows_addresses: boolean; can_change: boolean }
export const useOverview = () => useQuery({ queryKey: ['protection'], queryFn: () => api.get<Overview>('/org/security') })
const people = (n: number) => `${num(n)} ${n === 1 ? 'person' : 'people'}`
/** What each point of the checklist means, said as a fact about this organisation, and where to change it. */
export const POINTS: Record<string, { title: string; done: string; todo: (n: number) => string; go: string }> = {
  two_factor: { title: 'Everyone uses two-factor authentication', done: 'It is required, or everyone has set it up.', todo: (n) => `${people(n)} can sign in with a password alone. Require a second step.`, go: '?tab=rules' },
  owners_two_factor: { title: 'Owners use two-factor authentication', done: 'Every owner has a second step.', todo: (n) => `${n === 1 ? 'One owner has' : `${num(n)} owners have`} only a password. Owners can change everything, so start with them.`, go: '/settings/security' },
  second_owner: { title: 'More than one owner', done: 'Somebody else can step in.', todo: () => 'If the only owner loses access, nobody can change these settings. Make a second person owner.', go: '/settings/members' },
  domains: { title: 'Your email domain is verified', done: 'You have shown that a domain is yours.', todo: () => 'Needed for single sign-on and for provisioning.', go: '?tab=sign-in' },
  sso: { title: 'Single sign-on', done: 'People can sign in with their work account.', todo: () => 'Let people sign in with their work account, so leaving the company ends their access here too.', go: '?tab=sign-in' },
  sso_required: { title: 'Single sign-on is required', done: 'Passwords no longer open this organisation, except for owners.', todo: () => 'Until it is, a password still works beside it.', go: '?tab=sign-in' },
  provisioning: { title: 'Accounts follow your directory', done: 'Your provider adds and removes people here.', todo: () => 'Somebody who leaves keeps their access until you remove them by hand.', go: '?tab=sign-in' },
  tokens: { title: 'Access tokens run out', done: 'New tokens have an end date.', todo: (n) => `${num(n)} ${n === 1 ? 'token never expires' : 'tokens never expire'}. Set a longest life and replace ${n === 1 ? 'it' : 'them'}.`, go: '?tab=access' },
  links: { title: 'Public links', done: 'Nothing is shared by a public link.', todo: (n) => `${num(n)} public ${n === 1 ? 'link is' : 'links are'} open to anyone who has the address. Check that each is still wanted.`, go: '?tab=access' },
  guests: { title: 'People from outside', done: 'There are no guests.', todo: (n) => `${n === 1 ? 'One guest has' : `${num(n)} guests have`} access to what you shared. Check that each still needs it.`, go: '/settings/members' },
  sessions: { title: 'Sessions end by themselves', done: 'People are signed out after a while.', todo: () => 'A forgotten browser stays signed in for up to 30 days.', go: '?tab=rules' },
  backups: { title: 'Backups are recent', done: 'A backup was made in time.', todo: () => 'No recent backup was reported by this server.', go: '/settings/server' },
  viruses: { title: 'Uploads are checked for viruses', done: 'The scanner answers. A file with a virus is refused and noted in the log.', todo: () => 'No scanner answers on this server. Whoever runs it can start one; the guide to running Keystead says how.', go: '?tab=log' },
  log_copy: { title: 'The security log is copied elsewhere', done: 'A copy is sent to your own system.', todo: () => 'With a copy outside, not even somebody with access to this server can quietly shorten the log.', go: '?tab=log' },
}
const TABS = [{ value: 'overview', label: 'Checklist' }, { value: 'sign-in', label: 'Single sign-on' }, { value: 'rules', label: 'Rules' }, { value: 'access', label: 'Open access' }, { value: 'log', label: 'Security log' }]

export function Protection() {
  const sp = useSearchParams(), router = useRouter(), q = useOverview(), me = useMe().data, tab = TABS.find((t) => t.value === sp.get('tab'))?.value ?? 'overview', go = (t: string) => router.replace(`/settings/protection?tab=${t}`, { scroll: false })
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!q.data || !me) return <Skeleton className="h-96" />
  const v = q.data, left = v.checklist.filter((c) => !c.ok).length
  return <Tabs data-action="settings.protection.tabs" value={tab} onChange={go} tabs={TABS}>
    {!v.can_change && tab !== 'access' && tab !== 'log' && <p role="note" className="mt-4 rounded-md bg-sunken px-3 py-2.5 text-sm text-ink-2">You can see these settings. Only owners can change them.</p>}
    <TabPanel value="overview" className="pt-5"><p className="mb-3 text-ink-2">{left ? `${v.checklist.length - left} of ${v.checklist.length} in place. Not every organisation needs all of them; owners' accounts and two-factor authentication matter most.` : 'Everything on this list is in place.'}</p>
      <ul className="divide-y divide-line border-y border-line">{v.checklist.map((c) => { const p = POINTS[c.id]; if (!p) return null; return <li key={c.id} data-item={c.id} data-value={c.ok ? 'ok' : 'open'}><button data-action="settings.protection.point" onClick={() => (p.go.startsWith('?') ? router.replace(`/settings/protection${p.go}`, { scroll: false }) : router.push(p.go))} className="flex w-full items-start gap-3 py-3 text-left hover:bg-hover">{c.ok ? <Check aria-hidden className="mt-0.5 size-4 shrink-0 text-ok" /> : <CircleAlert aria-hidden className="mt-0.5 size-4 shrink-0 text-warn" />}<span className="min-w-0 flex-1"><span className="block text-sm font-medium">{p.title}<span className="sr-only">{c.ok ? ', in place' : ', open'}</span></span><span className="block text-sm text-ink-2">{c.ok ? p.done : p.todo(c.count)}</span></span><ChevronRight aria-hidden className="mt-0.5 size-4 shrink-0 text-ink-3" /></button></li> })}</ul></TabPanel>
    <TabPanel value="sign-in" className="pt-6"><SignIn owner={v.can_change} proven={(v.counts.domains ?? 0) > 0} outside={v.counts.outside_domains ?? 0} /></TabPanel>
    <TabPanel value="rules" className="pt-6"><Rules v={v} me={me} /></TabPanel>
    <TabPanel value="access" className="pt-6"><Access /></TabPanel>
    <TabPanel value="log" className="pt-6"><Log v={v} /><Opens /></TabPanel>
  </Tabs>
}
