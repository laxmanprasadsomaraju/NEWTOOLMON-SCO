'use client'
import { Network, Pencil, Trash2 } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import { qs } from '@/lib/api'
import { titleOf } from '@/lib/browse'
import { useCan, useRemove, useResource, useRow, useSchema, type Field } from '@/lib/data'
import { ago, human } from '@/lib/format'
import { recordUrl } from '@/lib/record-url'
import { useRows } from '@/lib/rows'
import { CustomValue, useCustomFields } from '@/components/custom-fields'
import { ActivityView } from '@/components/dashboards/work-views'
import { RecordDialog, Value } from '@/components/records'
import { Button, Confirm, Empty, ErrorState, PageFrame, Skeleton, Tabs, UserAvatar } from '@/components/ui'
import { UpdatesThread } from '@/components/updates'
type Ev = Parameters<typeof ActivityView>[0]['rows'][number]
export function RecordPage({ resource, id }: { resource: string; id: string }) {
  const schema = useSchema(), r = useResource(resource), q = useRow(resource, r ? id : null), defs = useCustomFields(r ? resource : undefined), router = useRouter(), can = useCan(), del = useRemove(resource), [edit, setEdit] = useState(false), [ask, setAsk] = useState(false), [tab, setTab] = useState('updates'), events = useRows<Ev>(['activity', resource, id], `/events${qs({ object_type: r?.singular, object_id: id, limit: 100 })}`, !!r && tab === 'activity')
  const crumbs = [{ label: 'All records', href: '/r' }, ...(r ? [{ label: r.label, href: `/r/${r.key}` }] : [])]
  if (schema.error || q.error) return <PageFrame title="Record" crumbs={crumbs}><ErrorState error={(schema.error ?? q.error)!} retry={() => { void schema.refetch(); void q.refetch() }} /></PageFrame>
  if (schema.data && !r) return <PageFrame title="Record" crumbs={crumbs}><Empty title="There is no such record type" body="It may not exist, or you may not have access to it." /></PageFrame>
  if (!r || !q.data) return <PageFrame title="Record" crumbs={crumbs}><Skeleton className="h-96" /></PageFrame>
  const row = q.data, name = titleOf(r, row), all = schema.data?.resources ?? [], empty = <span className="text-ink-3">Empty</span>
  const show = (f: Field) => {
    const v = row[f.name]; if (v === null || v === undefined || v === '' || (typeof v === 'object' && !Object.keys(v).length)) return empty; if (f.type === 'json') return <pre className="max-h-72 overflow-auto rounded-md bg-sunken p-2 font-mono text-xs whitespace-pre-wrap">{JSON.stringify(v, null, 2)}</pre>
    if (f.type === 'long') return <p className="whitespace-pre-wrap">{String(v)}</p>; if (f.type === 'uuid') return <span className="font-mono text-xs break-all">{String(v)}</span>
    const to = f.type === 'ref' && typeof f.of === 'string' && f.of !== 'users' ? recordUrl(f.of, String(v), all) : null; return to ? <Link data-action="browse.record.open-record" href={to} className="text-accent-ink hover:underline">{row._labels?.[f.name] ?? 'Open record'}</Link> : <Value field={f} row={row} />
  }
  const line = (key: string, label: string, body: React.ReactNode) => <div key={key} className="grid gap-x-4 gap-y-0.5 border-b border-line py-2 text-sm sm:grid-cols-[11rem_minmax(0,1fr)]"><dt className="text-ink-2">{label}</dt><dd className="min-w-0 break-words">{body}</dd></div>
  return <PageFrame title={name} crumbs={crumbs} actions={<>{can('ontology') && <Link data-action="browse.record.connections" href={`/ontology/${r.singular}/${id}`} className="inline-flex h-8.5 items-center gap-1.5 rounded-md border border-line-strong px-3 text-sm font-medium hover:bg-hover"><Network className="size-4" /><span className="max-sm:sr-only">Connections</span></Link>}{r.can_write && <><Button data-action="browse.record.edit" icon={Pencil} onClick={() => setEdit(true)}>Edit</Button><Button data-action="browse.record.delete" icon={Trash2} variant="ghost" onClick={() => setAsk(true)}>Delete</Button></>}</>}>
    <div className="grid gap-8 xl:grid-cols-[minmax(0,3fr)_minmax(20rem,2fr)]"><section><h2 className="sr-only">Fields</h2><dl className="border-t border-line">{r.fields.map((f) => line(f.name, human(f.name), show(f)))}{defs.map((d) => line(`custom.${d.key}`, d.name, <CustomValue def={d} value={row.custom?.[d.key]} />))}</dl><p className="mt-3 flex flex-wrap items-center gap-x-1.5 text-xs text-ink-3">{row.created_at && <><span>Created {ago(row.created_at)}{row.created_by && ' by'}</span></>}{row.created_by && <UserAvatar id={row.created_by} size={16} withName />}{row.updated_at && row.updated_at !== row.created_at && <span>Changed {ago(row.updated_at)}</span>}</p></section>
      <section><Tabs data-action="browse.record.tabs" value={tab} onChange={setTab} tabs={[{ value: 'updates', label: 'Updates' }, { value: 'activity', label: 'Activity' }]} /><div className="pt-4">{tab === 'updates' ? <UpdatesThread objectType={r.singular} objectId={id} /> : events.error ? <ErrorState error={events.error} retry={() => events.refetch()} /> : !events.data ? <Skeleton className="h-40" /> : <ActivityView rows={events.data} link={false} />}</div></section></div>
    <RecordDialog resource={resource} open={edit} onOpenChange={setEdit} row={row} /><Confirm data-action="browse.record.page.delete" open={ask} onOpenChange={setAsk} title={`Delete “${name}”?`} body="It moves to the trash and can be restored." action="Delete" loading={del.isPending} onConfirm={() => del.mutate(id, { onSuccess: () => router.push(`/r/${resource}`) })} /></PageFrame>
}
