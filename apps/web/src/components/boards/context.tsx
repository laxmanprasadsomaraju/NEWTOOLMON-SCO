'use client'
/** One board's schema, people and permissions, shared by every view, the item panel and the public renderer. */
import { usePlace } from '@/lib/panes'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { createContext, useCallback, useContext, useMemo, type ReactNode } from 'react'
import { api, type Filter } from '@/lib/api'
import { queryLocal } from '@/lib/boards/filters'
import { addLabels, overlay, useOverlay } from '@/lib/boards/overlay'
import type { Access, Board, BoardFull, Column, ColumnTypeInfo, Group, Item, Names, PersonRef, SortRule, View } from '@/lib/boards/types'
import { useList, useMe, useMembers, useResource } from '@/lib/data'
import { Skeleton } from '@/components/ui'
import { NoAccess } from './access'
import { useActions, type Actions } from './actions'

/** Lists arrive as `{data}` or as a bare array. */
export const rows = <T,>(r: { data: T[] } | T[] | null | undefined): T[] => (Array.isArray(r) ? r : r?.data ?? [])
export type PersonInfo = { id: string; kind: 'user' | 'team'; name: string; color?: string; avatar?: string | null; active: boolean }
export type BoardCtx = {
  boardId: string; board: Board; groups: Group[]; columns: Column[]; subColumns: Column[]; views: View[]; members: BoardFull['members']; access: Access
  can: { structure: boolean; items: boolean; manage: boolean }; names: Names; people: Map<string, PersonInfo>; me?: string; weekStart: number; workdays: number[]; hoursPerDay: number
  act: Actions; openItem: (id: string | null) => void; /** Public page: no sign-in, so nothing may call private endpoints. */ shared: boolean
}
const Ctx = createContext<BoardCtx | null>(null)
export const useBoard = () => { const c = useContext(Ctx); if (!c) throw new Error('useBoard outside a board'); return c }
export const BoardContext = Ctx.Provider
export const byPos = <T extends { position: number }>(l: T[]) => [...l].sort((a, b) => a.position - b.position)
export const sortColumns = (l: Column[], scope: 'item' | 'subitem') => byPos(l.filter((c) => (c.scope ?? 'item') === scope && !c.hidden).map((c) => (c.settings ? c : { ...c, settings: {} })))

export const useBoardMeta = (id: string) => useQuery({ queryKey: ['board', id, 'meta'], queryFn: () => api.get<BoardFull>(`/boards/${id}`), staleTime: 60_000 })
export const useColumnTypes = (enabled = true) => useQuery({ enabled, queryKey: ['column-types'], queryFn: () => api.get<ColumnTypeInfo[] | { data: ColumnTypeInfo[] }>('/column-types').then(rows), staleTime: Infinity })
export function useNames(): { names: Names; people: Map<string, PersonInfo> } {
  const members = useMembers().data, teams = useList('teams', { limit: 500 }, !!useResource('teams')).data?.data, tags = useList('tags', { limit: 1000 }, !!useResource('tags')).data?.data, labels = useOverlay((s) => s.labels), me = useMe().data?.user.id
  return useMemo(() => {
    const people = new Map<string, PersonInfo>(); for (const m of members ?? []) people.set(m.user_id, { id: m.user_id, kind: 'user', name: m.name, color: m.color, avatar: m.avatar_url, active: m.active })
    for (const t of teams ?? []) people.set(t.id, { id: t.id, kind: 'team', name: t.name, color: t.color, active: true })
    return { people, names: { users: new Map((members ?? []).map((m) => [m.user_id, m.name])), teams: new Map((teams ?? []).map((t) => [t.id, t.name as string])), tags: new Map((tags ?? []).map((t) => [t.id, { name: t.name as string, color: t.color as string }])), labels, me } }
  }, [members, teams, tags, labels, me])
}
export function BoardProvider({ id, openItem, children, fallback }: { id: string; openItem: (id: string | null) => void; children: ReactNode; fallback?: ReactNode }) {
  const place = usePlace(), meta = useBoardMeta(id), act = useActions(id), { names, people } = useNames(), org = useMe().data?.org, d = meta.data
  const value = useMemo((): BoardCtx | null => {
    if (!d) return null
    const can = d.can ?? { structure: d.access === 'owner' || (d.access === 'editor' && d.board.permissions === 'edit'), items: d.access !== 'viewer' && d.board.permissions !== 'view', manage: d.access === 'owner' }
    return { boardId: id, board: { ...d.board, settings: d.board.settings ?? {} }, groups: byPos(d.groups), columns: sortColumns(d.columns, 'item'), subColumns: sortColumns(d.columns, 'subitem'), views: byPos(d.views), members: d.members ?? [], access: d.access, can, names, people, me: names.me, weekStart: org?.week_start ?? 1, workdays: org?.workdays ?? [1, 2, 3, 4, 5], hoursPerDay: Number(org?.hours_per_day ?? 8), act, openItem, shared: false }
  }, [d, id, names, people, org, act, openItem])
  if (meta.error && !d) { const item = new URL(place.href()).searchParams.get('item'); return <NoAccess error={meta.error} kind={item ? 'item' : 'board'} id={item ?? id} retry={() => meta.refetch()} /> }
  if (!value) return <>{fallback ?? <div className="grid gap-2 p-6"><Skeleton className="h-7 w-60" /><Skeleton className="h-8" /><Skeleton className="h-[50vh]" /></div>}</>
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>
}
export const person = (c: Pick<BoardCtx, 'people'>, p: PersonRef): PersonInfo => c.people.get(p.id) ?? { id: p.id, kind: p.kind, name: 'Someone who left', active: false }
/** Refresh the board's schema after changing columns, groups, views or settings. */
export function useBoardChange() { const qc = useQueryClient(), { boardId } = useBoard(); return useCallback(() => qc.invalidateQueries({ queryKey: ['board', boardId] }), [qc, boardId]) }

type ItemPage = { data: Item[]; total: number; labels?: Record<string, string> }
export type ItemQuery = { filter?: Filter; sort?: SortRule[]; q?: string; include_subitems?: boolean; parent_id?: string; archived?: boolean }
const PAGE = 1000
/** Beyond this the browser, not the engine, is the bottleneck; the view says so and offers to filter. */
export const MAX_ITEMS = 10_000
export async function fetchItems(board: string, q: ItemQuery) {
  const get = (offset: number) => api.post<ItemPage>(`/boards/${board}/items/query`, { ...q, limit: PAGE, offset }), first = await get(0)
  const pages = [first, ...(await Promise.all(Array.from({ length: Math.max(0, Math.ceil(Math.min(first.total, MAX_ITEMS) / PAGE) - 1) }, (_, i) => get((i + 1) * PAGE))))], seen = new Set<string>()
  pages.forEach((p) => addLabels(p.labels))
  // Rows can shift between pages while others edit; keep the first copy of each.
  return { items: pages.flatMap((p) => p.data).filter((i) => !seen.has(i.id) && !!seen.add(i.id)), total: first.total }
}
const Static = createContext<Item[] | null>(null)
/** Items of a public page. They came with the page, so searching and sorting happen here. */
export const SharedItems = Static.Provider
export const useSharedItems = () => useContext(Static)
export function useItems(q: ItemQuery, enabled = true) {
  const { boardId, columns, names } = useBoard(), fixed = useContext(Static), s = useOverlay(), r = useQuery({ queryKey: ['board', boardId, 'items', q], queryFn: () => fetchItems(boardId, q), enabled: enabled && !fixed, placeholderData: (prev, pq) => (pq?.queryKey[1] === boardId && !q.parent_id ? prev : undefined) })
  const sorted = !!q.sort?.length, { ops, fresh, added, gone } = s, items = useMemo(() => {
    if (fixed) return queryLocal(fixed, q, columns, names)
    const list = overlay(r.data?.items ?? [], { ops, fresh, added, gone }, r.dataUpdatedAt, (i) => i.board_id === boardId && !q.archived && (q.parent_id ? i.parent_id === q.parent_id : !!q.include_subitems || !i.parent_id))
    return sorted ? list : list.sort((a, b) => a.position - b.position || a.seq - b.seq)
  }, [r.data, r.dataUpdatedAt, ops, fresh, added, gone, sorted, boardId, q.parent_id, q.include_subitems, q.archived, fixed, columns, names, fixed ? q : null])
  return { ...r, items, total: fixed ? items.length : r.data?.total ?? 0 }
}
export function useItem(id: string | null | undefined) {
  const s = useOverlay(), r = useQuery({ queryKey: ['item', id], queryFn: () => api.get<Item>(`/items/${id}`).then((i) => { addLabels(i.labels); return i }), enabled: !!id && !id.startsWith('tmp-') })
  return { ...r, item: useMemo(() => (r.data ? overlay([r.data], s)[0] ?? null : null), [r.data, s]) }
}
