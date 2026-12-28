'use client'
/** Somebody leaves: what they have, what a colleague takes over, and one button that ends the rest. */
import { useState } from 'react'
import Link from 'next/link'
import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import { useAction } from '@/lib/data'
import { coverUrl } from '@/components/cover/lib'
import { RefPicker } from '@/components/records'
import { Button, Checkbox, Dialog, ErrorState, FormField, Skeleton } from '@/components/ui'
import { Tick } from './parts'

type Thing = { id: string; title: string | null; note: string | null; object_type: string | null; by_agent: boolean; hand_over: boolean }
type Has = { key: string; label: string; count: number; can_hand_over: boolean; ends: boolean; without: string; things: Thing[] }
type Work = { kind: string; label: string; count: number }
type Leaving = { name: string; role: string; active: boolean; last_owner: boolean; has: Has[]; work: { total: number; work: Work[]; on_private_boards: number } }
type Counted = { key: string; label: string; count: number }
type Done = { ended: Counted[]; handed_on: Counted[]; goes_on: Counted[]; refused: { key: string; label: string; id: string; why: string }[]; work: { total: number; left: { why: string }[] } | null; work_error: string | null; removed: boolean }
const list = (l: Counted[]) => l.map((x) => `${x.label} (${x.count})`).join(', ')
/** An address stays the same for whoever takes it over, so whoever leaves still knows it. */
const KNOWN = ['links', 'agreement_forms', 'webhooks']
export function Leave({ user, name, remove: gone, onClose }: { user: string; name: string; remove: boolean; onClose: () => void }) {
  const q = useQuery({ queryKey: ['leaving', user], queryFn: () => api.get<Leaving>(`/org/members/${user}/leave`), staleTime: 0, refetchOnWindowFocus: false }), [to, setTo] = useState<string | null>(null), [flip, setFlip] = useState<string[]>([]), [skip, setSkip] = useState<string[]>([]), [remove, setRemove] = useState(gone)
  const v = q.data, has = v?.has ?? [], pass = has.filter((h) => h.can_hand_over), work = v?.work.work ?? [], takes = (t: Thing) => t.hand_over !== flip.includes(t.id), kinds = work.map((w) => w.kind).filter((k) => !skip.includes(k)), ends = has.filter((h) => !h.can_hand_over)
  const go = useAction(() => api.post<Done>(`/org/members/${user}/leave`, { ...(to ? { to, hand_over: pass.flatMap((h) => h.things.filter(takes).map((t) => t.id)), work: kinds } : {}), remove }), ['members', 'invites', 'open-work', 'projects', 'companies', 'contacts', 'deals', 'boards', 'items', 'security']), r = go.data
  const back = useAction(() => api.patch(`/org/members/${user}`, { active: true }), ['members'])
  const turn = (l: string[], k: string) => (l.includes(k) ? l.filter((x) => x !== k) : [...l, k])
  return <Dialog data-action="settings.leave.dialog" open onOpenChange={onClose} size="lg" title={r ? `${name} is out` : `${name} leaves`} description={r ? undefined : 'Access ends the moment you confirm, on every device.'}
    footer={r ? <><Button data-action="settings.leave.undo" className={r.removed ? 'hidden' : ''} loading={back.isPending} onClick={() => back.mutate(undefined, { onSuccess: onClose })}>Let {name} back in</Button><Button data-action="settings.leave.done" variant="primary" onClick={onClose}>Done</Button></> : <><Button data-action="settings.leave.cancel" onClick={onClose}>Cancel</Button><Button data-action="settings.leave.end" variant="danger" disabled={!v || v.last_owner || to === user} loading={go.isPending} onClick={() => go.mutate(undefined)}>{remove ? 'End access and remove' : 'End access'}</Button></>}>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !v ? <Skeleton className="h-64" /> : r ? <div className="grid gap-3 text-sm" role="status">
      <p>{r.ended.length ? `Ended: ${list(r.ended)}.` : 'Nothing was left to end.'}</p>{r.handed_on.length > 0 && <p>Handed on: {list(r.handed_on)}.</p>}{r.goes_on.length > 0 && <p>Goes on without a new owner: {list(r.goes_on)}.</p>}{!!r.work?.total && <p>Open work handed over: {r.work.total}.</p>}
      {!!r.work?.left.length && <div><p className="font-medium">{r.work.left.length} stayed with {name}</p><ul className="mt-1 list-disc pl-5 text-ink-2">{[...new Set(r.work.left.map((l) => l.why))].slice(0, 5).map((w) => <li key={w}>{w}</li>)}</ul></div>}
      {r.refused.length > 0 && <p>Not handed on: {[...new Set(r.refused.map((x) => `${x.label}. ${x.why}`))].join('; ')}.</p>}{r.work_error && <p role="alert" className="text-danger">Access has ended, but the open work wasn't handed over: {r.work_error}{remove && ' They stay in the list until it is.'}</p>}
      {!r.removed && <p className="text-ink-2">Letting {name} back in restores the account and its rights. Ended sessions, keys, agents and links stay ended.</p>}</div>
    : <div className="grid gap-5"><FormField label="Who takes over" hint="Leave it empty to only end access. You can hand over open work later.">{(p) => <RefPicker data-action="settings.leave.to" {...p} resource="users" value={to} onChange={(x) => setTo(x)} />}</FormField>
      {v.last_owner && <p role="alert" className="text-sm text-danger">{name} is the last owner. Make somebody else an owner first.</p>}{to === user && <p role="alert" className="text-sm text-danger">Choose somebody else.</p>}
      <section><h3 className="text-sm font-medium">Ends now</h3><p className="mt-1 text-sm text-ink-2" data-item="ends">{ends.length ? `${list(ends)}.` : 'They have no open sessions, keys or agents.'} Their password and passkeys no longer open this organisation.</p></section>
      {pass.length > 0 && <section><h3 className="text-sm font-medium">{to ? 'Goes to your colleague, if ticked' : 'What they set up'}</h3><ul className="mt-1 divide-y divide-line border-y border-line">{pass.map((h) => <li key={h.key} data-item={h.key} className="py-2 text-sm"><div className="flex items-baseline gap-3"><span className="flex-1 font-medium">{h.label}</span>{!to && <span className="text-right text-ink-2">{h.count}, {h.without.charAt(0).toLowerCase() + h.without.slice(1)}</span>}</div>
        {to && <>{KNOWN.includes(h.key) && <p className="text-ink-2">{h.key === 'webhooks' ? 'Unticked ones are switched off.' : `Unticked ones end. The address stays the same, so ${name} still knows it.`}</p>}<ul>{h.things.map((t) => <li key={t.id} data-item={t.id}><label className="flex items-center gap-3 py-1"><Checkbox data-action="settings.leave.thing" label={`${h.label}: ${t.title ?? 'private'}`} checked={takes(t)} onChange={() => setFlip(turn(flip, t.id))} /><span className="min-w-0 flex-1 truncate">{t.title || 'Something private'}</span><span className="shrink-0 text-ink-2">{t.by_agent ? 'Set up by an agent' : t.note}</span></label></li>)}</ul>{h.count > h.things.length && <p className="text-ink-2">{h.count - h.things.length} more: {h.without.toLowerCase()}.</p>}</>}</li>)}</ul></section>}
      {v.work.total > 0 && <section><h3 className="text-sm font-medium">Open work</h3>{to ? <ul className="mt-1 divide-y divide-line border-y border-line">{work.map((w) => <li key={w.kind} data-item={w.kind}><label className="flex items-center gap-3 py-2 text-sm"><Checkbox data-action="settings.leave.work" label={w.label} checked={!skip.includes(w.kind)} onChange={() => setSkip(turn(skip, w.kind))} /><span className="flex-1">{w.label}</span><span className="text-ink-2 tabular-nums">{w.count}</span></label></li>)}</ul> : <p className="mt-1 text-sm text-ink-2">{v.work.total} open {v.work.total === 1 ? 'thing stays' : 'things stay'} in {name}'s name until you hand over.</p>}{v.active && <p className="mt-2 text-sm"><Link data-action="settings.leave.split" className="link" href={coverUrl({ user, good: true, back: 'leaves' })}>Split it, and their booked hours, between several colleagues first</Link></p>}{v.work.on_private_boards > 0 && <p className="mt-1 text-sm text-ink-2">{v.work.on_private_boards} more on private boards you can't open.</p>}</section>}
      <div><Tick data-action="settings.leave.remove" label="Also take them off the member list" checked={remove} onChange={setRemove} /><p className="mt-1 pl-6 text-sm text-ink-2">{remove ? 'Coming back takes a new invitation. Their work, comments and time stay.' : 'You can let them back in with one click. Old keys and links stay ended.'}</p></div></div>}</Dialog>
}
