'use client'
import { useInfiniteQuery } from '@tanstack/react-query'
import { UserPlus } from 'lucide-react'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api, type Row } from '@/lib/api'
import { useAction, useCan } from '@/lib/data'
import { Button, Checkbox, Dialog, Empty, ErrorState, SearchInput, Select, Switch } from '@/components/ui'
import { Rows } from '@/components/business'
import { MAIL, useMailboxes } from './mail'

type Card = { first_name: string; last_name: string; email: string | null; phone: string | null; company: string | null; position: string | null; contact_id: string | null }
/** On the contacts page, for people who have connected a mailbox. */
export function FromMailbox() { const can = useCan()('crm', true), boxes = useMailboxes().data?.data; const [open, setOpen] = useState(false); if (!can || !boxes?.length) return null; return <><Button data-action="mail.contacts.from-mailbox" icon={UserPlus} onClick={() => setOpen(true)}>From my mailbox</Button><Contacts boxes={boxes} open={open} onClose={() => setOpen(false)} /></> }
/** Pick people from the address book there. Whoever is here already is shown and can't be picked. */
export function Contacts({ boxes, open, onClose }: { boxes: Row[]; open: boolean; onClose: () => void }) {
  const [box, setBox] = useState<string | null>(null), id = box ?? boxes[0]?.id; const q = useInfiniteQuery({ queryKey: ['mailbox_contacts', id], enabled: open && !!id, initialPageParam: '', queryFn: ({ pageParam }) => api.get<{ data: Card[]; next: string | null }>(`/mailboxes/${id}/contacts${pageParam ? `?page=${encodeURIComponent(pageParam)}` : ''}`), getNextPageParam: (l) => l.next ?? undefined })
  const all = useMemo(() => q.data?.pages.flatMap((p) => p.data) ?? [], [q.data]); const [find, setFind] = useState(''), [picked, setPicked] = useState<Set<number>>(new Set()), [firms, setFirms] = useState(true)
  const shown = all.map((c, i) => ({ c, i })).filter(({ c }) => !find.trim() || [c.first_name, c.last_name, c.email, c.company].join(' ').toLowerCase().includes(find.trim().toLowerCase())), fresh = shown.filter((x) => !x.c.contact_id); const on = fresh.filter((x) => picked.has(x.i)).length
  const pick = (is: number[], v: boolean) => setPicked((p) => { const n = new Set(p); for (const i of is) { if (v) n.add(i); else n.delete(i) } return n })
  const bring = useAction(async () => { const l = [...picked].map((i) => all[i]!).map(({ contact_id: _, ...c }) => c); let made = 0; for (let i = 0; i < l.length; i += 500) made += (await api.post<{ created: number }>(`/mailboxes/${id}/contacts`, { companies: firms, contacts: l.slice(i, i + 500) })).created; return made }, ['contacts', 'companies', 'mailbox_contacts'])
  return <Dialog data-action="mail.contacts" size="lg" open={open} onOpenChange={onClose} title="Contacts from your mailbox" description="Pick who should be a contact here. People who already are stay as they are." footer={<><Button data-action="mail.contacts.cancel" variant="ghost" onClick={onClose}>Cancel</Button><Button data-action="mail.contacts.add" variant="primary" loading={bring.isPending} disabled={!picked.size} onClick={() => bring.mutate(undefined, { onSuccess: (n) => { toast.success(`${n} ${n === 1 ? 'contact' : 'contacts'} added`); setPicked(new Set()); onClose() } })}>{picked.size ? `Add ${picked.size}` : 'Add'}</Button></>}>
    <div className="grid grid-cols-1 gap-3"><div className="flex flex-wrap gap-2"><SearchInput data-action="mail.contacts.search" className="min-w-40 flex-1" value={find} onChange={setFind} placeholder="Name, address or company" />{boxes.length > 1 && <Select data-action="mail.contacts.mailbox" className="w-56" value={id} onChange={(v) => { setBox(v); setPicked(new Set()) }} options={boxes.map((b) => ({ value: b.id, label: `${MAIL[b.provider]}: ${b.email}` }))} />}</div>
      {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : q.isPending ? <Rows n={5} /> : !all.length ? <Empty title="Your address book there is empty" /> : <><label className="flex w-fit items-center gap-2.5 px-3 text-sm"><Checkbox data-action="mail.contacts.all" label="Everybody new in this list" disabled={!fresh.length} checked={on === 0 ? false : on === fresh.length ? true : 'indeterminate'} onChange={(v) => pick(fresh.map((x) => x.i), v)} /><span aria-hidden>Everybody new in this list ({fresh.length})</span></label>
        <ul className="max-h-80 divide-y divide-line overflow-y-auto rounded-lg border border-line">{shown.map(({ c, i }) => { const name = `${c.first_name} ${c.last_name}`.trim(); return <li key={i} data-item={i}><label className="flex items-center gap-3 px-3 py-2"><Checkbox data-action="mail.contacts.pick" label={name} disabled={!!c.contact_id} checked={picked.has(i)} onChange={(v) => pick([i], v)} /><span className="min-w-0 flex-1"><span className="block truncate text-sm font-medium">{name}</span><span className="block truncate text-xs text-ink-3">{[c.email ?? c.phone, c.position, c.company].filter(Boolean).join(' · ')}</span></span>{c.contact_id && <span className="text-xs text-ink-3">Already here</span>}</label></li> })}</ul>
        {q.hasNextPage && <Button data-action="mail.contacts.more" className="justify-self-start" loading={q.isFetchingNextPage} onClick={() => q.fetchNextPage()}>Show more</Button>}
        <label className="flex items-center gap-2.5 text-sm"><Switch data-action="mail.contacts.companies" checked={firms} onChange={setFirms} label="Add their companies too" /><span aria-hidden>Add their companies too, when they aren’t here yet</span></label></>}</div>
  </Dialog>
}
