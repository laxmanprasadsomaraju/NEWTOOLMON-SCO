'use client'
/** What happened, newest first, in words. Used for a board, a view and one item. */
import { useInfiniteQuery } from '@tanstack/react-query'
import { ArrowRight, History } from 'lucide-react'
import { useState } from 'react'
import { api, qs } from '@/lib/api'
import { cellText, isDateLike, optionOf } from '@/lib/boards/cells'
import { ago, date, human } from '@/lib/format'
import { Avatar, Button, Empty, ErrorState, Pill, Select, Skeleton, Tip } from '@/components/ui'
import { useBoard } from './context'
import { CellView } from './cell-view'

type Change = { from?: unknown; to?: unknown }
type Ev = { id: string; verb: string; object_type: string; object_id: string; actor_id: string | null; actor_name: string | null; title: string | null; data: { changes?: Record<string, Change> } & Record<string, unknown> | null; created_at: string }
const VERBS: Record<string, string> = { created: 'created', updated: 'changed', deleted: 'deleted', restored: 'restored', archived: 'archived', unarchived: 'unarchived', moved: 'moved', duplicated: 'duplicated', commented: 'wrote an update on', update_posted: 'wrote an update on', submitted: 'sent in' }, QUIET = new Set(['position', 'version', 'updated_at', 'updated_by', 'computed'])
export function ActivityFeed({ itemId, className }: { itemId?: string; className?: string }) {
  const { boardId, openItem, people, columns, subColumns, groups, names, shared, members } = useBoard(), [who, setWho] = useState<string | null>(null), LIMIT = 50, where = itemId ? { object_type: 'item', object_id: itemId } : { board_id: boardId }
  const q = useInfiniteQuery({ queryKey: ['board', boardId, 'activity', where], enabled: !shared, initialPageParam: undefined as string | undefined, queryFn: ({ pageParam }) => api.get<{ data: Ev[] } | Ev[]>(`/events${qs({ ...where, before: pageParam, limit: LIMIT })}`).then((r) => (Array.isArray(r) ? r : r.data)), getNextPageParam: (l) => (l.length === LIMIT ? l.at(-1)!.id : undefined) })
  if (shared) return <Empty title="Activity isn't shared" />; if (q.isPending) return <div className="grid gap-2 p-1">{[1, 2, 3, 4].map((i) => <Skeleton key={i} className="h-10" />)}</div>; if (q.error) return <ErrorState error={q.error} retry={() => void q.refetch()} />
  const all = q.data.pages.flat(), list = all.filter((e) => !who || e.actor_id === who), col = (k: string) => [...columns, ...subColumns].find((c) => c.key === k)
  const value = (key: string, v: unknown) => { if (v === null || v === undefined || v === '') return <span className="text-ink-3">empty</span>; const c = key.startsWith('cells.') ? col(key.slice(6)) : undefined; if (c) { const o = c.type === 'status' && optionOf(c, v); if (o) return <Pill color={o.color}>{o.label}</Pill>; return isDateLike(c) || c.type === 'people' ? <CellView col={c} value={v} names /> : <span className="line-clamp-2">{cellText(c, v, names) || '–'}</span> } if (key === 'group_id') return <span>{groups.find((g) => g.id === v)?.name ?? 'another group'}</span>; return <span className="line-clamp-2">{typeof v === 'object' ? 'changed' : String(v)}</span> }
  const rows = list.map((e) => { const ch = Object.entries(e.data?.changes ?? {}).filter(([k]) => !QUIET.has(k)); return { e, ch } }).filter(({ e, ch }) => e.verb !== 'updated' || ch.length)
  return <div className={className}>{!itemId && members.length > 1 && <Select aria-label="Person" className="mb-3 h-7.5 w-48 text-sm" clearable placeholder="Everyone" value={who} options={members.map((m) => ({ value: m.user_id, label: people.get(m.user_id)?.name ?? 'Someone' }))} onChange={setWho} />}
    {rows.length ? <ol className="grid gap-3.5">{rows.map(({ e, ch }) => { const p = e.actor_id ? people.get(e.actor_id) : null, name = p?.name ?? e.actor_name ?? 'Automation'; return <li key={e.id} className="flex gap-2.5 text-sm"><Avatar name={name} src={p?.avatar} color={p?.color} size={24} /><div className="min-w-0 flex-1"><p className="text-ink-2"><span className="font-medium text-ink">{name}</span> {VERBS[e.verb] ?? human(e.verb).toLowerCase()} {!itemId || e.object_type !== 'item' ? e.object_type === 'item' && !['deleted'].includes(e.verb) ? <button className="font-medium text-ink hover:underline" onClick={() => openItem(e.object_id)}>{e.title ?? 'an item'}</button> : <span>{e.object_type === 'item' ? '' : `${human(e.object_type).toLowerCase()} `}{e.title}</span> : ch.length ? '' : 'this'} <Tip label={date(e.created_at, 'd MMM yyyy, HH:mm')}><time dateTime={e.created_at} className="text-xs whitespace-nowrap text-ink-3">{ago(e.created_at)}</time></Tip></p>
      {ch.length > 0 && <ul className="mt-1 grid gap-1">{ch.slice(0, 8).map(([k, c]) => <li key={k} className="flex flex-wrap items-center gap-1.5 text-xs"><span className="text-ink-3">{k.startsWith('cells.') ? col(k.slice(6))?.name ?? 'Deleted column' : human(k)}</span>{value(k, c.from)}<ArrowRight aria-label="to" className="size-3 text-ink-3" />{value(k, c.to)}</li>)}</ul>}</div></li> })}</ol> : <Empty icon={History} title="Nothing here yet" body="Changes show up as people work." />}{q.hasNextPage && <Button className="mt-4" loading={q.isFetchingNextPage} onClick={() => void q.fetchNextPage()}>Load older</Button>}</div>
}
