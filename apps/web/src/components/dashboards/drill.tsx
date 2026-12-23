'use client'
import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import type { Filter } from '@/lib/api'
import { useResource, useSchema } from '@/lib/data'
import { boardIdOf, useFields } from '@/lib/fields'
import { toCsv, download, fileName } from '@/lib/csv'
import { recordUrl } from '@/lib/record-url'
import { Button, Dialog, ErrorState, Skeleton } from '@/components/ui'
import { fetchRecords } from './data'
import { rawOf } from './field-value'
import { RecordsView, titleOf } from './work-views'
export type DrillTarget = { title: string; source: string; filter: Filter }
/** The rows behind a figure. */
export function DrillDialog({ target, onClose }: { target: DrillTarget | null; onClose: () => void }) {
  const [page, setPage] = useState(0), fields = useFields(target?.source), board = boardIdOf(target?.source), res = useResource(board ? '' : target?.source ?? ''), all = useSchema().data?.resources, size = 50
  const q = useQuery({ queryKey: [...(board ? ['board', board] : [target?.source]), 'drill', target?.filter, page], enabled: !!target, queryFn: () => fetchRecords(target!.source, { filter: target!.filter, limit: size, offset: page * size }) }); const total = q.data?.total ?? 0
  const save = async () => { const r = await fetchRecords(target!.source, { filter: target!.filter, limit: 1000 }), cols = [{ key: '_t', label: 'Name' }, ...fields.filter((f) => f.key !== (res?.title ?? 'name')).map((f) => ({ key: f.key, label: f.label }))]; download(`${fileName(target!.title)}.csv`, toCsv(cols, r.data.map((x) => ({ _t: titleOf(x, res?.title), ...Object.fromEntries(fields.map((f) => [f.key, x._labels?.[f.key] ?? f.options?.find((o) => o.value === rawOf(x, f.key))?.label ?? rawOf(x, f.key)])) }))), 'text/csv') }
  return <Dialog data-action="dashboards.drill.open-title" open={!!target} onOpenChange={(v) => { if (!v) { setPage(0); onClose() } }} title={target?.title ?? ''} description={q.data && `${total} ${total === 1 ? 'record' : 'records'}`} size="lg" footer={<><Button data-action="dashboards.drill.export-csv" onClick={() => void save()} disabled={!total}>Export CSV</Button>{total > size && <><Button data-action="dashboards.drill.previous" disabled={!page} onClick={() => setPage(page - 1)}>Previous</Button><Button data-action="dashboards.drill.next" disabled={(page + 1) * size >= total} onClick={() => setPage(page + 1)}>Next</Button></>}</>}>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-60" /> : <RecordsView rows={q.data.data} total={0} fields={fields} titleKey={res?.title} open={(r) => recordUrl(board ? 'item' : res?.singular ?? '', r.id, all)} />}</Dialog>
}
