'use client'
import { Download } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import { toast } from 'sonner'
import { api, qs, type Page, type Row } from '@/lib/api'
import { browseColumns, canCreateHere, csvValue } from '@/lib/browse'
import { download, fileName, toCsv } from '@/lib/csv'
import { useResource, useSchema, type Module, type Resource } from '@/lib/data'
import { human } from '@/lib/format'
import { recordUrl } from '@/lib/record-url'
import { Icon } from '@/components/icon'
import { RecordTable } from '@/components/records'
import { Button, Empty, ErrorState, PageFrame, SearchInput, Skeleton } from '@/components/ui'
const AREA: Record<Module, string> = { work: 'Work', crm: 'Clients and sales', projects: 'Projects', resourcing: 'Planning', time: 'Time', finance: 'Finance', agreements: 'Agreements', ontology: 'Ontology', onboarding: 'Onboarding', admin: 'Administration', privacy: 'Privacy' }
export function BrowseAll() {
  const q = useSchema(), [find, setFind] = useState(''), hit = (q.data?.resources ?? []).filter((r) => `${r.label} ${r.key}`.toLowerCase().includes(find.toLowerCase()))
  return <PageFrame title="All records" toolbar={<SearchInput data-action="browse.find-a-record-type" value={find} onChange={setFind} placeholder="Find a record type" />}>{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-96" /> : !hit.length ? <Empty title={`Nothing matches “${find}”`} /> : <div className="grid gap-7">{(Object.keys(AREA) as Module[]).map((m) => [m, hit.filter((r) => r.module === m)] as const).filter(([, l]) => l.length).map(([m, l]) => <section key={m}><h2 className="mb-2 text-sm text-ink-2">{AREA[m]}</h2><ul className="grid gap-x-6 sm:grid-cols-2 lg:grid-cols-3">{l.map((r) => <li key={r.key} data-item={r.key}><Link data-action="browse.open-label" href={`/r/${r.key}`} className="flex h-10 items-center gap-2.5 border-b border-line text-sm hover:bg-hover"><Icon name={r.icon} className="size-4 text-ink-3" /><span className="font-medium">{r.label}</span><span className="ml-auto font-mono text-xs text-ink-3 max-sm:hidden">{r.key}</span></Link></li>)}</ul></section>)}</div>}</PageFrame>
}
async function everything(r: Resource) {
  const rows: Row[] = []; for (;;) { const p = await api.get<Page>(`/r/${r.key}${qs({ limit: 500, offset: rows.length, sort: 'id' })}`); rows.push(...p.data); if (!p.data.length || rows.length >= p.total) return rows }
}
export function Browse({ resource }: { resource: string }) {
  const q = useSchema(), r = useResource(resource), router = useRouter(), [busy, setBusy] = useState(false), schema = q.data?.resources ?? []
  if (q.error) return <PageFrame title="Records"><ErrorState error={q.error} retry={() => q.refetch()} /></PageFrame>; if (!q.data) return <PageFrame title="Records"><Skeleton className="h-96" /></PageFrame>
  if (!r) return <PageFrame title="Records" crumbs={[{ label: 'All records', href: '/r' }]}><Empty title="There is no such record type" body="It may not exist, or you may not have access to it." /></PageFrame>
  const save = async () => { setBusy(true); try { const rows = await everything(r); download(`${fileName(r.label)}.csv`, toCsv([{ key: 'id', label: 'id' }, ...r.fields.map((f) => ({ key: f.name, label: f.name }))], rows.map((x) => ({ id: x.id, ...Object.fromEntries(r.fields.map((f) => [f.name, csvValue(f, x)])) }))), 'text/csv') } catch (e) { toast.error('Nothing was downloaded', { description: e instanceof Error ? e.message : undefined }) } finally { setBusy(false) } }
  return <PageFrame title={r.label} crumbs={[{ label: 'All records', href: '/r' }]} actions={<Button data-action="browse.download-csv" icon={Download} loading={busy} onClick={save}>Download CSV</Button>}><RecordTable key={r.key} resource={r.key} columns={browseColumns(r)} canCreate={canCreateHere(r)} onOpen={(x) => router.push(recordUrl(r.singular, x.id, schema) ?? `/r/${r.key}/${x.id}`)} empty={{ title: `No ${r.label.toLowerCase()} yet`, body: canCreateHere(r) ? undefined : `${human(r.label)} appear here once they exist.` }} /></PageFrame>
}
