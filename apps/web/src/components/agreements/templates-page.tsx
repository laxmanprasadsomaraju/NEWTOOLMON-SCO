'use client'
import { FileStack, Plus } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import type { Row } from '@/lib/api'
import { useCan, useList, useSave } from '@/lib/data'
import { KIND_NAME } from '@/lib/agreements/status'
import type { Kind } from '@/lib/agreements/types'
import { Button, Empty, ErrorState, PageFrame, Pill, SearchInput, Skeleton, Tabs } from '@/components/ui'
import { Gate, useParam } from '@/components/business'
import { PaperTabs } from './hub'
import { NewAgreement } from './new-agreement'

export const CRUMB = { label: 'Agreements', href: '/agreements' }
function List() {
  const router = useRouter(), can = useCan()('agreements', true), [q, setQ] = useState(''), [view, setView] = useParam('view', 'use'), [use, setUse] = useState<Row | null>(null), save = useSave('agreement_templates'), list = useList('agreement_templates', { filter: { field: 'archived', op: view === 'archived' ? 'eq' : 'ne', value: true }, sort: 'category,name', limit: 500 }), rows = (list.data?.data ?? []).filter((t) => `${t.name} ${t.category ?? ''} ${t.description ?? ''}`.toLowerCase().includes(q.toLowerCase())), groups = [...new Set(rows.map((t) => t.category || 'Other'))]
  const add = () => save.mutate({ name: 'New template', format: 'rich', roles: [{ key: 'us', name: 'Us', order: 1, auth: 'link', role: 'signer' }, { key: 'client', name: 'Client', order: 2, auth: 'link', role: 'signer' }], fields: [], settings: {} }, { onSuccess: (r) => router.push(`/agreements/templates/${(r as Row).id}`) })
  return <PageFrame title="Templates" icon={FileStack} tabs={<PaperTabs />} toolbar={<><Tabs data-action="agreements.templates-page.tabs" className="mr-2" value={view} onChange={setView} tabs={[{ value: 'use', label: 'In use' }, { value: 'archived', label: 'Archived' }]} /><SearchInput data-action="agreements.templates-page.search-templates" value={q} onChange={setQ} placeholder="Search templates" /></>} actions={can && <Button data-action="agreements.templates-page.new-template" variant="primary" icon={Plus} loading={save.isPending} onClick={add}>New template</Button>}>
    {list.error ? <ErrorState error={list.error} retry={() => list.refetch()} /> : !list.data ? <Skeleton className="h-80" /> : !rows.length ? <Empty icon={FileStack} title={q ? `Nothing matches “${q}”` : view === 'archived' ? 'Nothing is archived' : 'No templates yet'} body={q ? undefined : 'Save a finished agreement as a template, or write one here.'} /> : <div className="grid gap-7">{groups.map((g) => <section key={g}><h2 className="mb-2 text-base">{g}</h2><ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">{rows.filter((t) => (t.category || 'Other') === g).map((t) => <li key={t.id} data-item={t.id} className="card flex flex-col gap-2 p-4"><Link data-action="agreements.templates-page.open-agreements" href={`/agreements/templates/${t.id}`} className="font-medium hover:underline">{t.name}</Link><p className="line-clamp-3 flex-1 text-sm text-ink-2">{t.description}</p><div className="flex items-center gap-2">{t.settings?.kind && <Pill>{KIND_NAME[t.settings.kind as Kind]?.label}</Pill>}{t.builtin && <span className="text-xs text-ink-3">Comes with Keystead</span>}{can && view !== 'archived' && <Button data-action="agreements.templates-page.use" className="ml-auto" onClick={() => setUse(t)}>Use</Button>}</div></li>)}</ul></section>)}</div>}
    <NewAgreement open={!!use} onOpenChange={() => setUse(null)} template={use} /></PageFrame>
}
export function TemplatesPage() { return <Gate module="agreements" title="Templates"><List /></Gate> }
