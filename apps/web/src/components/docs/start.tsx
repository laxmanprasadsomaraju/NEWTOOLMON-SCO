'use client'
import { FileText, Plus } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { useCan } from '@/lib/data'
import { ago } from '@/lib/format'
import { Icon } from '@/components/icon'
import { Button, Empty, ErrorState, Skeleton, UserAvatar } from '@/components/ui'
import { NewDocDialog } from './new-doc'
import { useDocTree } from './use-doc'
export function DocsStart() {
  const q = useDocTree('doc'), can = useCan()('work', true), [add, setAdd] = useState(false); const rows = [...(q.data ?? [])].sort((a, b) => String(b.updated_at).localeCompare(String(a.updated_at))).slice(0, 15)
  return <div className="mx-auto max-w-3xl px-6 py-8"><div className="mb-4 flex items-center"><h1 className="flex-1 text-xl">Recently edited</h1>{can && <Button data-action="docs.start.new-page" variant="primary" icon={Plus} onClick={() => setAdd(true)}>New page</Button>}</div>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : q.isPending ? <div className="grid gap-2">{Array.from({ length: 6 }, (_, i) => <Skeleton key={i} className="h-10" />)}</div> : !rows.length ? <Empty icon={FileText} title="Nothing written yet" body="Meeting notes, briefs, how-tos: pages can sit inside each other and link to any record." /> : <ul className="divide-y divide-line border-y border-line">{rows.map((d) => <li key={d.id} data-item={d.id}><Link data-action="docs.start.untitled" href={`/docs/${d.id}`} className="flex h-11 items-center gap-3 px-2 hover:bg-hover"><Icon name={d.icon ?? 'file-text'} className="size-4 text-ink-3" /><span className="min-w-0 flex-1 truncate font-medium">{d.title || 'Untitled'}</span><UserAvatar id={d.created_by} size={20} /><span className="w-28 text-right text-xs text-ink-3">{ago(d.updated_at)}</span></Link></li>)}</ul>}<NewDocDialog open={add} onOpenChange={setAdd} /></div>
}
