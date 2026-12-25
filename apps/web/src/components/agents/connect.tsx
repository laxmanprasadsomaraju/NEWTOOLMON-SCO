'use client'
import { CheckCircle2, KeyRound, Loader2 } from 'lucide-react'
import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import { useAction, useMe } from '@/lib/data'
import { ago } from '@/lib/format'
import { OUTCOME, type Agent, type Calls, type Setup } from '@/lib/agents'
import { Button, Confirm, ErrorState, Skeleton } from '@/components/ui'
import { useState } from 'react'
import { Setups } from './parts'

/** Shows the first call as it arrives, so nobody has to wonder whether the settings were right. */
function Waiting({ id, since }: { id: string; since: number }) {
  const q = useQuery({ queryKey: ['agents', 'first-call', id, since], queryFn: () => api.get<Calls>(`/agents/${id}/calls?after=${since}&limit=1`), refetchInterval: (x) => (x.state.data?.data.length ? false : 2000) }), c = q.data?.data[0]
  return <p role="status" data-item="first-call" data-value={c ? 'arrived' : 'waiting'} className="flex items-center gap-2 rounded-md bg-sunken px-3 py-2.5 text-sm">{c ? <><CheckCircle2 className="size-4 shrink-0 text-ok" /><span>Connected. The first call came {ago(c.at)}: {c.what} ({OUTCOME[c.outcome].toLowerCase()}).</span></> : <><Loader2 className="size-4 shrink-0 animate-spin text-ink-3" /><span className="text-ink-2">Waiting for its first call. Paste the settings, then ask it something such as “Who am I in Keystead?”</span></>}</p>
}
export function Connect({ a, fresh }: { a: Agent; fresh?: boolean }) {
  const me = useMe().data, mine = a.user_id === me?.user.id, may = me?.policy?.tokens !== false, [ask, setAsk] = useState(false)
  // The old key is dead and nobody has seen the new one yet, so whatever comes after this call came with it.
  const make = useAction(async () => ({ ...(await api.post<{ key: string; connect: Setup[] }>(`/agents/${a.id}/key`)), since: (await api.get<Calls>(`/agents/${a.id}/calls?limit=1`)).data[0]?.id ?? 0 }), ['agents'], true), blank = useQuery({ queryKey: ['agents', 'setups', a.id], queryFn: () => api.get<{ setups: Setup[] }>(`/agents/${a.id}/connect`), enabled: !make.data })
  const over = a.status === 'ended' || a.status === 'expired'
  if (over) return <p className="text-sm text-ink-2">This agent has ended, so it can&apos;t connect any more.</p>
  return <div className="grid grid-cols-[minmax(0,1fr)] gap-4">
    {make.data ? <p role="status" className="text-sm"><b className="font-medium">Its key is in the settings below and is shown only now.</b> Treat it like a password. If you lose it, make a new one.</p> : <div className="flex flex-wrap items-center gap-3"><p className="min-w-56 flex-1 text-sm text-ink-2">{!mine ? `Only ${a.user_name} can make its key.` : a.has_key ? <>It has a key that starts with <span className="font-mono text-xs">{a.key_prefix}</span>. A new key replaces it.</> : 'It needs a key of its own. The settings to paste come with it.'}</p>{mine && may && <Button data-action="agents.connect.make-key" variant={a.has_key ? 'secondary' : 'primary'} icon={KeyRound} loading={make.isPending} onClick={() => (a.has_key ? setAsk(true) : make.mutate(undefined))}>{a.has_key ? 'Make a new key' : 'Make its key'}</Button>}</div>}
    {mine && !may && <p className="text-sm text-ink-2">Your organisation decides who may make keys, and that isn&apos;t you at the moment. Ask an administrator.</p>}{make.error && <p role="alert" className="text-sm text-danger">{make.error.message}</p>}
    {make.data ? <Setups setups={make.data.connect} /> : blank.error ? <ErrorState error={blank.error} retry={() => blank.refetch()} /> : !blank.data ? <Skeleton className="h-48" /> : (a.has_key || !mine || !fresh) && <Setups setups={blank.data.setups} />}
    {(make.data || (a.has_key && !a.last_used_at)) && a.status === 'active' && <Waiting id={a.id} since={make.data?.since ?? 0} />}
    <Confirm data-action="agents.connect.replace-key" open={ask} onOpenChange={setAsk} title="Make a new key?" body="Whatever uses the old key stops working until you paste the new one there." action="Make a new key" loading={make.isPending} onConfirm={() => { setAsk(false); make.mutate(undefined) }} />
  </div>
}
