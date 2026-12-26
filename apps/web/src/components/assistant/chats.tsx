'use client'
/** A person's own conversations: find one, name it, delete it. Nobody else can open them. */
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { MoreHorizontal, Pencil, Trash2 } from 'lucide-react'
import { useDeferredValue, useState } from 'react'
import { api, qs } from '@/lib/api'
import type { Chat } from '@/lib/assistant'
import { useAction } from '@/lib/data'
import { ago, cn } from '@/lib/format'
import { Button, Confirm, Dialog, Empty, ErrorState, FormField, IconButton, Input, Menu, SearchInput, Skeleton } from '@/components/ui'

export function Chats({ at, onOpen }: { at: string | null; onOpen: (id: string | null) => void }) {
  const [text, setText] = useState(''), find = useDeferredValue(text.trim()), [most, setMost] = useState(30), q = useQuery({ queryKey: ['assistant', 'chats', find, most], queryFn: () => api.get<{ data: Chat[]; total: number }>(`/assistant/chats${qs({ q: find, limit: most })}`), placeholderData: keepPreviousData }), [name, setName] = useState<Chat | null>(null), [gone, setGone] = useState<Chat | null>(null)
  const rename = useAction((c: Chat) => api.patch(`/assistant/chats/${c.id}`, { title: c.title.trim() }), ['assistant']), remove = useAction((id: string) => api.del(`/assistant/chats/${id}`), ['assistant'])
  return <div className="flex h-full min-h-0 flex-col gap-2 p-3"><SearchInput data-action="assistant.chats.search" placeholder="Search conversations" className="w-full" value={text} onChange={setText} />
    <div className="min-h-0 flex-1 overflow-y-auto">{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-40" /> : !q.data.data.length ? <Empty title={find ? 'Nothing found' : 'No conversations yet'} body={find ? 'Names, questions and answers are searched.' : 'What you ask is kept here, for you alone.'} /> : <ul className="grid grid-cols-[minmax(0,1fr)] gap-px">{q.data.data.map((c) => <li key={c.id} data-item={c.id} className={cn('group flex items-center rounded-md hover:bg-hover', at === c.id && 'bg-hover')}><button type="button" data-action="assistant.chats.open" aria-current={at === c.id || undefined} onClick={() => onOpen(c.id)} className="min-w-0 flex-1 px-2 py-1.5 text-left"><span className="block truncate text-sm">{c.title}</span><span className="block text-xs text-ink-3">{c.running ? 'Answering now' : ago(c.last_at)}</span></button>
      <Menu align="end" trigger={<IconButton data-action="assistant.chats.more" label={`More for ${c.title}`} icon={MoreHorizontal} />} items={[{ act: 'assistant.chats.rename', label: 'Rename', icon: Pencil, onSelect: () => setName(c) }, { act: 'assistant.chats.delete', label: 'Delete', icon: Trash2, danger: true, onSelect: () => setGone(c) }]} /></li>)}</ul>}
      {q.data && q.data.total > q.data.data.length && <Button data-action="assistant.chats.older" size="sm" variant="ghost" className="mt-1 w-full" onClick={() => setMost(200)}>Show older ones</Button>}</div>
    {name && <Dialog data-action="assistant.chats.name" open size="sm" onOpenChange={() => setName(null)} title="Rename" footer={<Button data-action="assistant.chats.save-name" variant="primary" disabled={!name.title.trim()} loading={rename.isPending} onClick={() => rename.mutate(name, { onSuccess: () => setName(null) })}>Save</Button>}><FormField label="Name" error={rename.error?.message}>{(p) => <Input data-action="assistant.chats.new-name" {...p} maxLength={200} value={name.title} onChange={(e) => setName({ ...name, title: e.target.value })} />}</FormField></Dialog>}
    <Confirm data-action="assistant.chats.delete-confirm" open={!!gone} onOpenChange={() => setGone(null)} title="Delete this conversation?" body="Its questions and answers are gone for good. Dashboards and reports you kept from it stay." action="Delete it" loading={remove.isPending} onConfirm={() => remove.mutate(gone!.id, { onSuccess: () => { if (at === gone!.id) onOpen(null); setGone(null) } })} />
  </div>
}
