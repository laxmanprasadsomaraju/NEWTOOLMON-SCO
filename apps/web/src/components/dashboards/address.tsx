'use client'
/** Readable addresses: /d/<name> opens a dashboard or saved report, and the dialog that gives one. */
import { useQuery } from '@tanstack/react-query'
import { useRouter } from 'next/navigation'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { api, ApiError, qs } from '@/lib/api'
import { useAction } from '@/lib/data'
import { CopyField } from '@/components/settings/invite-dialog'
import { SavedReport } from '@/components/reports/builder'
import { Button, Dialog, Empty, ErrorState, FormField, Input, PageFrame, Skeleton } from '@/components/ui'
import { DashboardPage } from './page'

export type Paged = 'dashboard' | 'saved_report'
type Address = { name: string | null; url: string; before: string[]; suggested: string }
export function NamedPage({ name }: { name: string }) {
  const router = useRouter(), q = useQuery({ queryKey: ['addresses', 'find', name], retry: false, queryFn: () => api.get<{ object_type: Paged; object_id: string; name: string | null }>(`/addresses/${encodeURIComponent(name)}`) }), to = q.data
  // An address from before leads on to the one of today, with the filters it came with.
  useEffect(() => { if (to?.name && to.name !== name) router.replace(`/d/${to.name}${location.search}`) }, [to, name, router])
  if (q.error) return <PageFrame title="Nothing here">{q.error instanceof ApiError && q.error.status === 404 ? <Empty title="This address leads nowhere" body="It may have been taken away, or you don’t have access. Ask whoever gave it to you." /> : <ErrorState error={q.error} retry={() => q.refetch()} />}</PageFrame>
  return !to ? <div className="p-6"><Skeleton className="h-72" /></div> : to.object_type === 'dashboard' ? <DashboardPage id={to.object_id} /> : <SavedReport id={to.object_id} />
}

/** `search`: what the address keeps of the filters now. */
export function AddressDialog({ type, id, can, onClose }: { type: Paged; id: string; can: boolean; onClose: () => void }) {
  const q = useQuery({ queryKey: ['addresses', type, id], queryFn: () => api.get<Address>(`/addresses${qs({ object_type: type, object_id: id })}`) }), a = q.data
  return <Dialog data-action="dashboards.address.dialog" open onOpenChange={onClose} title="Address of this page" description="For people in your team. It opens only for those who have access.">{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !a ? <Skeleton className="h-28" /> : <Form key={a.name ?? ''} type={type} id={id} a={a} can={can} />}</Dialog>
}
function Form({ type, id, a, can }: { type: Paged; id: string; a: Address; can: boolean }) {
  const [name, setName] = useState(a.name ?? a.suggested), at = a.name ? `/d/${a.name}` : type === 'dashboard' ? `/dashboards/${id}` : `/reports/saved/${id}`, f = new URLSearchParams(location.search).get('f'), save = useAction((n: string | null) => api.put('/addresses', { object_type: type, object_id: id, name: n }), ['addresses'], true), error = save.error
  return <div className="grid gap-5"><div className="grid gap-1.5"><p className="text-sm font-medium text-ink-2">Address now</p><CopyField label="Address" value={location.origin + at} />{f && <><p className="mt-2 text-sm font-medium text-ink-2">With the filters as they are now</p><CopyField label="Address with filters" value={`${location.origin}${at}?f=${encodeURIComponent(f)}`} /></>}</div>
    {can && <form className="grid gap-3" onSubmit={(e) => { e.preventDefault(); if (name.trim() && name !== a.name) save.mutate(name.trim(), { onSuccess: () => { toast('Address changed') } }) }}><FormField label={a.name ? 'Change it to' : 'Give it a name people can read'} hint={a.name ? 'The old address keeps leading here.' : undefined} error={error?.message}>{(p) => <div className="flex items-center gap-2"><span className="shrink-0 text-sm text-ink-3">/d/</span><Input data-action="dashboards.address.name" {...p} value={name} maxLength={60} spellCheck={false} onChange={(e) => setName(e.target.value)} /></div>}</FormField><div className="flex gap-2"><Button data-action="dashboards.address.save" type="submit" variant="primary" disabled={!name.trim() || name === a.name} loading={save.isPending}>Save address</Button>{a.name && <Button data-action="dashboards.address.remove" type="button" variant="ghost" onClick={() => save.mutate(null)}>Remove the name</Button>}</div></form>}
    {a.before.length > 0 && <p className="text-sm text-ink-2">Also leads here: {a.before.map((b) => `/d/${b}`).join(', ')}</p>}</div>
}
