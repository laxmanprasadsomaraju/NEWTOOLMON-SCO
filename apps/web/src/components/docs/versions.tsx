'use client'
import { useState } from 'react'
import { api } from '@/lib/api'
import { useAction } from '@/lib/data'
import { cn, date } from '@/lib/format'
import { useRows } from '@/lib/rows'
import { RichText } from '@/components/editor'
import { Button, Dialog, Empty, ErrorState, Skeleton, UserAvatar } from '@/components/ui'
type Version = { id?: string; version: number; title: string; content?: Record<string, unknown> | null; created_at: string; created_by?: string | null }
export function VersionsDialog({ id, open, onOpenChange, onRestored, canRestore, preview = true }: { id: string; open: boolean; onOpenChange: (v: boolean) => void; onRestored: () => void; canRestore: boolean; preview?: boolean }) {
  const q = useRows<Version>(['doc_versions', id], `/docs/${id}/versions`, open), [at, setAt] = useState<number | null>(null), rows = q.data ?? [], cur = rows.find((v) => v.version === at) ?? rows[0]
  const back = useAction((v: number) => api.post(`/docs/${id}/versions/${v}/restore`), ['doc_versions'])
  return <Dialog data-action="docs.versions.version-history" open={open} onOpenChange={onOpenChange} title="Version history" size={preview ? 'xl' : 'md'} description="Restoring keeps the current text as a version too, so nothing is lost." footer={canRestore && cur && <Button data-action="docs.versions.restore-version" variant="primary" loading={back.isPending} onClick={() => back.mutate(cur.version, { onSuccess: () => { onRestored(); onOpenChange(false) } })}>Restore version {cur.version}</Button>}>
    {q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : q.isPending ? <Skeleton className="h-64" /> : !rows.length ? <Empty title="No earlier versions" body="Versions are kept as people edit." /> : <div className={cn(preview && 'grid gap-5 md:grid-cols-[220px_minmax(0,1fr)]')}><ul className="max-h-[60vh] overflow-y-auto">{rows.map((v) => <li key={v.version} data-item={v.version}><button data-action="docs.versions.version" aria-current={cur?.version === v.version} onClick={() => setAt(v.version)} className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-hover aria-[current=true]:bg-active"><UserAvatar id={v.created_by} size={22} /><span className="min-w-0"><span className="block truncate font-medium">Version {v.version}</span><span className="text-xs text-ink-3">{date(v.created_at, 'd MMM yyyy HH:mm')}</span></span></button></li>)}</ul>
      {preview && cur && <article className="max-h-[60vh] overflow-y-auto border-line md:border-l md:pl-5"><h2 className="text-xl">{cur.title || 'Untitled'}</h2>{cur.content ? <div className="prose-ks mt-2"><RichText key={cur.version} value={cur.content} /></div> : <p className="mt-2 text-ink-2">No preview for this version. You can still restore it.</p>}</article>}</div>}</Dialog>
}
