'use client'
import { useQuery } from '@tanstack/react-query'
import { Link2, X } from 'lucide-react'
import Link from 'next/link'
import { useDeferredValue, useState } from 'react'
import { api, qs, type Row } from '@/lib/api'
import { useSchema } from '@/lib/data'
import { human } from '@/lib/format'
import { recordUrl, resourceOf } from '@/lib/record-url'
import type { Hit } from '@/components/shell/command'
import { Icon } from '@/components/icon'
import { Dialog, IconButton, SearchInput, Spinner } from '@/components/ui'
const SPECIAL: Record<string, string> = { item: 'square-check', board: 'table', file: 'paperclip' }
export function ObjectSearch({ open, onOpenChange, title, onPick, exclude }: { open: boolean; onOpenChange: (v: boolean) => void; title: string; onPick: (h: Hit) => void; exclude?: string }) {
  const [q, setQ] = useState(''), dq = useDeferredValue(q.trim()), res = useSchema().data?.resources; const hits = useQuery({ queryKey: ['search', dq], queryFn: () => api.get<{ results: Hit[] }>(`/search${qs({ q: dq })}`), enabled: open && dq.length > 1 }); const rows = (hits.data?.results ?? []).filter((h) => h.id !== exclude)
  return <Dialog data-action="docs.link-object.nothing-matches" open={open} onOpenChange={onOpenChange} title={title}><SearchInput data-action="docs.link-object.search-items-projects-companies" value={q} onChange={setQ} placeholder="Search items, projects, companies" className="w-full" /><div className="mt-2 min-h-24">{hits.isFetching ? <Spinner className="mx-auto mt-6" /> : dq.length > 1 && !rows.length ? <p className="py-6 text-center text-sm text-ink-3">Nothing matches “{dq}”.</p> : rows.map((h) => <button data-action="docs.link-object.open-title" key={h.type + h.id} data-item={h.type + h.id} onClick={() => { onPick(h); onOpenChange(false); setQ('') }} className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-hover"><Icon name={resourceOf(h.type, res)?.icon ?? SPECIAL[h.type]} className="size-4 text-ink-3" /><span className="truncate">{h.title}</span><span className="ml-auto text-xs text-ink-3">{human(h.type)}</span></button>)}</div></Dialog>
}
/** The record a page belongs to. Resolves its title, since the page only stores the reference. */
export function LinkedObject({ type, id, onRemove }: { type: string; id: string; onRemove?: () => void }) {
  const res = useSchema().data?.resources, r = resourceOf(type, res); const path = type === 'item' ? `/items/${id}` : type === 'board' ? `/boards/${id}` : r ? `/r/${r.key}/${id}` : null
  const q = useQuery({ queryKey: [r?.key ?? type, 'row', id], queryFn: () => api.get<Row>(path!), enabled: !!path }); const row = q.data?.board ?? q.data, title = row ? row[r?.title ?? 'name'] : null; const url = recordUrl(type, id, res)
  return <span className="inline-flex h-7 max-w-64 items-center gap-1.5 rounded-md border border-line pr-1 pl-2 text-sm"><Link2 className="size-3.5 shrink-0 text-ink-3" />{url ? <Link data-action="docs.link-object.link" href={url} className="truncate hover:underline">{title ?? human(type)}</Link> : <span className="truncate">{title ?? human(type)}</span>}{onRemove && <IconButton data-action="docs.link-object.remove-link" label="Remove link" icon={X} onClick={onRemove} className="size-5 [&_svg]:size-3.5" />}</span>
}
