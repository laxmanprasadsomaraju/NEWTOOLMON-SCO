'use client'
import { Link2, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { api } from '@/lib/api'
import { useAction } from '@/lib/data'
import { date } from '@/lib/format'
import { useRows } from '@/lib/rows'
import { CopyField } from '@/components/settings/invite-dialog'
import { Button, Dialog, ErrorState, FormField, IconButton, Input, Select, Skeleton } from '@/components/ui'
type ShareLink = { id: string; url?: string; token?: string; access: 'view' | 'approve'; expires_at?: string | null; views?: number; has_password?: boolean; created_at: string }
/** Public links to one object. `approve` lets the reader accept or decline and is only offered for documents. */
export function ShareDialog({ objectType, objectId, open, onOpenChange, title }: { objectType: 'document' | 'doc' | 'dashboard' | 'board'; objectId: string; open: boolean; onOpenChange: (v: boolean) => void; title?: string }) {
  const q = useRows<ShareLink>(['share_links', objectType, objectId], `/share-links?object_type=${objectType}&object_id=${objectId}`, open)
  const [access, setAccess] = useState('view'), [password, setPassword] = useState(''), [expires, setExpires] = useState(''), [fresh, setFresh] = useState<string | null>(null)
  const make = useAction(() => api.post<{ id: string; url: string }>('/share-links', { object_type: objectType, object_id: objectId, access, password: password || undefined, expires_at: expires ? new Date(`${expires}T23:59:59`).toISOString() : undefined }), ['share_links'], true), drop = useAction((id: string) => api.del(`/share-links/${id}`), ['share_links'])
  const abs = (u: string) => (u.startsWith('http') || typeof location === 'undefined' ? u : location.origin + u), urlOf = (l: ShareLink) => l.url ?? (l.token ? `/s/${l.token}` : null)
  return <Dialog data-action="share-dialog.share-outside-your-organisation" open={open} onOpenChange={(v) => { if (!v) { setFresh(null); setPassword(''); make.reset() } onOpenChange(v) }} title={title ?? 'Share outside your organisation'} description="Anyone with a link can open it without an account. Delete a link to stop access.">
    {fresh && <div role="status" className="mb-4 grid gap-1.5 rounded-lg bg-ok-soft p-3"><p className="text-sm font-medium text-ok">Link ready</p><CopyField label="New share link" value={abs(fresh)} /></div>}
    <form className="grid gap-3 sm:grid-cols-2" onSubmit={(e) => { e.preventDefault(); make.mutate(undefined, { onSuccess: (r) => { setFresh(r.url); setPassword('') } }) }}>
      {objectType === 'document' && <FormField label="They can" className="sm:col-span-2">{(p) => <Select data-action="share-dialog.they-can" {...p} value={access} onChange={(v) => v && setAccess(v)} options={[{ value: 'view', label: 'View' }, { value: 'approve', label: 'View and accept or decline' }]} />}</FormField>}
      <FormField label="Password" hint="Optional">{(p) => <Input data-action="share-dialog.password" {...p} autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} />}</FormField><FormField label="Stops working after" hint="Optional">{(p) => <Input data-action="share-dialog.stops-working-after" {...p} type="date" min={new Date().toISOString().slice(0, 10)} value={expires} onChange={(e) => setExpires(e.target.value)} />}</FormField>
      {make.error && <p role="alert" className="text-sm text-danger sm:col-span-2">{make.error.message}</p>}<div className="sm:col-span-2"><Button data-action="share-dialog.create-link" type="submit" variant="primary" icon={Link2} loading={make.isPending}>Create link</Button></div></form>
    <h3 className="mt-6 mb-2 text-sm">Existing links</h3>{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : q.isPending ? <Skeleton className="h-10" /> : !q.data.length ? <p className="text-sm text-ink-2">Nobody outside your organisation has access.</p> : <ul className="divide-y divide-line">{q.data.map((l) => { const u = urlOf(l); return <li key={l.id} data-item={l.id} className="flex items-center gap-2 py-2"><div className="min-w-0 flex-1">{u ? <CopyField label="Share link" value={abs(u)} /> : <span className="text-sm">Link created {date(l.created_at)}</span>}<p className="mt-1 text-xs text-ink-3">{[l.access === 'approve' ? 'Can accept or decline' : 'View only', l.has_password && 'Password', l.expires_at ? `Until ${date(l.expires_at)}` : 'No end date', l.views !== undefined && `Opened ${l.views} ${l.views === 1 ? 'time' : 'times'}`].filter(Boolean).join(' · ')}</p></div><IconButton data-action="share-dialog.delete-link" label="Delete link" icon={Trash2} onClick={() => drop.mutate(l.id)} /></li> })}</ul>}</Dialog>
}
