'use client'
import { LayoutTemplate, Pencil, Trash2 } from 'lucide-react'
import { useState } from 'react'
import type { Row } from '@/lib/api'
import { useCan, useList, useRemove } from '@/lib/data'
import { ago, human } from '@/lib/format'
import { Icon } from '@/components/icon'
import { RecordDialog } from '@/components/records'
import { Confirm, Empty, ErrorState, IconButton, Select, Skeleton } from '@/components/ui'
const MADE: Record<string, string> = { board: 'Open a board’s menu and save it as a template.', project: 'Save a project as a template from its page.', doc: 'Save a doc as a template from its menu.', dashboard: 'Save a dashboard as a template from its menu.' }
export function Templates() {
  const [kind, setKind] = useState<string | null>(null), q = useList('templates', { filter: kind ? { field: 'kind', op: 'eq', value: kind } : undefined, sort: 'name', limit: 500 }), can = useCan()('work', true), del = useRemove('templates'), [edit, setEdit] = useState<Row | null>(null), [gone, setGone] = useState<Row | null>(null)
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />
  return <div className="grid gap-4"><p className="max-w-prose text-sm text-ink-2">Templates your organisation saved. They are offered whenever someone creates a new one of the same kind.</p><Select data-action="settings.templates.kind" aria-label="Kind" placeholder="Every kind" clearable className="w-44" value={kind} options={['board', 'project', 'document', 'item', 'doc', 'dashboard', 'email'].map((k) => ({ value: k, label: human(k) }))} onChange={setKind} />
    {!q.data ? <Skeleton className="h-60" /> : !q.data.data.length ? <Empty icon={LayoutTemplate} title="No saved templates" body={(kind && MADE[kind]) || MADE.board} /> : <ul className="divide-y divide-line border-y border-line">{q.data.data.map((t) => <li key={t.id} data-item={t.id} className="flex items-center gap-3 py-2.5"><Icon name={t.icon ?? 'layout-template'} className="size-4 text-ink-3" /><div className="min-w-0 flex-1"><p className="truncate text-sm font-medium">{t.name}</p><p className="truncate text-sm text-ink-2">{[human(t.kind), t.category, t.description].filter(Boolean).join(', ')}{t.created_at && `, saved ${ago(t.created_at)}`}</p></div>{can && !t.builtin && <><IconButton data-action="settings.templates.edit" label={`Edit ${t.name}`} icon={Pencil} onClick={() => setEdit(t)} /><IconButton data-action="settings.templates.delete" label={`Delete ${t.name}`} icon={Trash2} onClick={() => setGone(t)} /></>}</li>)}</ul>}
    <RecordDialog resource="templates" open={!!edit} onOpenChange={() => setEdit(null)} row={edit} fields={['name', 'description', 'category', 'icon']} /><Confirm data-action="settings.templates.delete-2" open={!!gone} onOpenChange={() => setGone(null)} title={`Delete “${gone?.name}”?`} body="Things already made from it stay as they are." action="Delete template" loading={del.isPending} onConfirm={() => gone && del.mutate(gone.id, { onSuccess: () => setGone(null) })} /></div>
}
