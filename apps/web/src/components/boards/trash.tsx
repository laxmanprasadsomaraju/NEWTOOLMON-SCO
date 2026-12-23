'use client'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { RotateCcw, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { ago, human } from '@/lib/format'
import { Button, Empty, ErrorState, PageFrame, SearchInput, Select, Skeleton } from '@/components/ui'
type Gone = { type: string; id: string; title: string | null; deleted_at: string; board_id?: string | null; board_name?: string | null }
const pathFor = (t: Gone) => (['item', 'items'].includes(t.type) ? `/items/${t.id}/restore` : ['board', 'boards'].includes(t.type) ? `/boards/${t.id}/restore` : ['groups', 'columns'].includes(t.type) ? `/${t.type}/${t.id}/restore` : `/r/${t.type}/${t.id}/restore`)
const one = (t: string) => human(t.endsWith('ies') ? `${t.slice(0, -3)}y` : t.replace(/s$/, ''))
export function Trash() {
  const qc = useQueryClient(), q = useQuery({ queryKey: ['trash'], queryFn: () => api.get<{ data: Gone[] }>('/trash').then((r) => r.data) }), [text, setText] = useState(''), [type, setType] = useState<string | null>(null), [busy, setBusy] = useState<Set<string>>(new Set()), list = (q.data ?? []).filter((t) => (!type || t.type === type) && `${t.title ?? ''} ${t.board_name ?? ''}`.toLowerCase().includes(text.toLowerCase())), types = [...new Set((q.data ?? []).map((t) => t.type))]
  const back = async (t: Gone) => { setBusy((s) => new Set(s).add(t.id)); try { await api.post(pathFor(t)); toast(`${t.title || one(t.type)} restored`); await qc.invalidateQueries() } catch (e) { toast.error((e as Error).message) } setBusy((s) => { const n = new Set(s); n.delete(t.id); return n }) }
  return <PageFrame title="Trash" actions={<><SearchInput data-action="boards.trash.search-trash" value={text} onChange={setText} placeholder="Search trash" className="w-48" />{types.length > 1 && <Select data-action="boards.trash.kind" aria-label="Kind" className="h-7.5 w-40 text-sm" clearable placeholder="Everything" value={type} options={types.map((t) => ({ value: t, label: human(t) }))} onChange={setType} />}</>}>{q.isPending ? <Skeleton className="mx-auto h-80 max-w-4xl" /> : q.error ? <ErrorState error={q.error} retry={() => void q.refetch()} /> : !list.length ? <Empty icon={Trash2} title={q.data.length ? 'Nothing matches' : 'The trash is empty'} body={q.data.length ? undefined : 'Deleted boards, items and records wait here until you restore them.'} /> :
    <ul className="card mx-auto max-w-4xl overflow-hidden">{list.map((t) => <li key={`${t.type}${t.id}`} data-item={`${t.type}${t.id}`} className="flex min-h-12 items-center gap-3 border-t border-line px-4 first:border-t-0"><div className="min-w-0 flex-1 py-1.5"><p className="truncate text-sm font-medium">{t.title || 'Untitled'}</p><p className="truncate text-xs text-ink-3">{one(t.type)}{t.board_name && ` on ${t.board_name}`}, deleted {ago(t.deleted_at)}</p></div><Button data-action="boards.trash.restore" icon={RotateCcw} loading={busy.has(t.id)} onClick={() => void back(t)}>Restore</Button></li>)}</ul>}</PageFrame>
}
