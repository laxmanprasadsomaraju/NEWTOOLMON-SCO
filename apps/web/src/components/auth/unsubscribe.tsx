'use client'
import { useMutation, useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import { Button, Skeleton } from '@/components/ui'
import { TextLink } from './parts'
type Info = { email: string; kind: string | null; kind_label: string | null; source: string | null; /** Somebody without an account. */ outside?: boolean; /** Who writes to them. */ from?: string }
/** Opened from a mail, without signing in. Asks first, because some mail programs open every link by themselves. */
export function Unsubscribe({ token }: { token: string }) {
  const at = `/public/unsubscribe/${encodeURIComponent(token)}`, q = useQuery({ queryKey: ['unsubscribe', token], queryFn: () => api.get<Info>(at), retry: false }), stop = useMutation({ mutationFn: (what: string) => api.post(at, { what }) }), i = q.data
  if (q.isPending) return <Skeleton className="h-40" />
  const settings = <TextLink data-action="auth.unsubscribe.settings" href="/settings/notifications">Choose exactly what you get</TextLink>
  if (!i) return <div className="grid gap-3"><h1 className="text-2xl">This link doesn&apos;t work</h1><p className="text-ink-2">It may have been cut off by your mail program. Sign in to change what you get.</p><p>{settings}</p></div>
  if (stop.isSuccess) return <div role="status" className="grid gap-3"><h1 className="text-2xl">Done</h1><p className="text-ink-2">{i.email} no longer gets these emails. {!i.outside && 'They still arrive in the inbox of the app.'}</p>{!i.outside && <p>{settings}</p>}</div>
  if (i.outside) return <div className="grid gap-4"><h1 className="text-2xl">Stop these emails</h1><p className="text-ink-2">{i.from ? `${i.from} writes to ${i.email}. After this they send you nothing more of this kind.` : i.source ? `“${i.source}” is sent to ${i.email} regularly.` : `Nothing is sent to ${i.email} any more.`}</p>{(i.source || i.from) && <Button data-action="auth.unsubscribe.stop-outside" variant="primary" loading={stop.isPending} onClick={() => stop.mutate('all')}>Stop sending it</Button>}{stop.error && <p role="alert" className="text-sm text-danger">{stop.error.message}</p>}</div>
  const options = [i.source && ['source', `Nothing more from “${i.source}”`], i.kind_label && ['kind', `No emails about ${i.kind_label.toLowerCase()}`], ['all', 'No notification emails at all']].filter(Boolean) as [string, string][]
  return <div className="grid gap-4"><h1 className="text-2xl">Fewer emails</h1><p className="text-ink-2">For {i.email}. Emails about signing in and legal documents are still sent.</p><div className="grid gap-2">{options.map(([what, label], n) => <Button key={what} data-action="auth.unsubscribe.stop" data-item={what} variant={n ? 'secondary' : 'primary'} loading={stop.isPending && stop.variables === what} onClick={() => stop.mutate(what)}>{label}</Button>)}</div>{stop.error && <p role="alert" className="text-sm text-danger">{stop.error.message}</p>}<p>{settings}</p></div>
}
