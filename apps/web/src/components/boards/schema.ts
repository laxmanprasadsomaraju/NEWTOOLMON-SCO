'use client'
/** Changes to a board's structure: columns, groups, views, settings. Optimistic against the cached board. */
import { useQueryClient } from '@tanstack/react-query'
import { useMemo } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import type { Board, BoardFull, Column, ColumnSettings, ColumnType, Group, View, ViewSettings, ViewType } from '@/lib/boards/types'
import { useBoard } from './context'

export function useSchemaActions() {
  const qc = useQueryClient(), { boardId } = useBoard()
  return useMemo(() => {
    const key = ['board', boardId, 'meta'], all = () => qc.invalidateQueries({ queryKey: ['board', boardId] }), meta = () => qc.invalidateQueries({ queryKey: key })
    /** Applies `local` at once, then `run`; on failure the cached board is reloaded and the message shown. */
    async function go<T>(local: ((b: BoardFull) => BoardFull) | null, run: () => Promise<T>, reloadItems = false): Promise<T | null> {
      await qc.cancelQueries({ queryKey: key }); const before = qc.getQueryData<BoardFull>(key); if (local && before) qc.setQueryData(key, local(before))
      try { const r = await run(); void (reloadItems ? all() : meta()); return r } catch (e) { if (before) qc.setQueryData(key, before); void meta(); toast.error(e instanceof Error ? e.message : 'That change was not saved'); return null }
    }
    const patch = <T extends { id: string }>(l: T[], id: string, p: Partial<T>) => l.map((x) => (x.id === id ? { ...x, ...p } : x)), without = <T extends { id: string }>(l: T[], id: string) => l.filter((x) => x.id !== id)
    const undoable = (words: string, run: () => Promise<unknown>) => toast(words, { action: { label: 'Undo', onClick: () => void go(null, run, true) } })
    return {
      updateBoard: (p: Partial<Board>) => go((b) => ({ ...b, board: { ...b.board, ...p, settings: { ...b.board.settings, ...p.settings } } }), async () => { const r = await api.patch(`/boards/${boardId}`, p); void qc.invalidateQueries({ queryKey: ['boards'] }); return r }),
      updateColumn: (id: string, p: Partial<Column>) => go((b) => ({ ...b, columns: patch(b.columns, id, p) }), () => api.patch<Column>(`/columns/${id}`, p), !!p.type || !!p.settings),
      addColumn: (c: { name: string; type: ColumnType; settings: ColumnSettings; scope?: 'item' | 'subitem'; after?: string }) => go(null, () => api.post<Column>(`/boards/${boardId}/columns`, c), true),
      duplicateColumn: (id: string) => go(null, () => api.post(`/columns/${id}/duplicate`), true),
      deleteColumn: (c: Column) => go((b) => ({ ...b, columns: without(b.columns, c.id) }), async () => { await api.del(`/columns/${c.id}`); undoable(`${c.name} deleted`, () => api.post(`/columns/${c.id}/restore`)); return true }),
      addGroup: (g: { name: string; color?: string; position?: number }) => go(null, () => api.post<Group>(`/boards/${boardId}/groups`, g)),
      updateGroup: (id: string, p: Partial<Group>) => go((b) => ({ ...b, groups: patch(b.groups, id, p) }), () => api.patch(`/groups/${id}`, p)),
      duplicateGroup: (id: string) => go(null, () => api.post(`/groups/${id}/duplicate`), true),
      deleteGroup: (g: Group) => go((b) => ({ ...b, groups: without(b.groups, g.id) }), async () => { await api.del(`/groups/${g.id}`); undoable(`${g.name} deleted`, () => api.post(`/groups/${g.id}/restore`)); return true }, true),
      addView: (v: { name: string; type: ViewType; settings?: ViewSettings; personal?: boolean; position?: number }) => go(null, () => api.post<View>(`/boards/${boardId}/views`, v)),
      updateView: (id: string, p: Partial<View>) => go((b) => ({ ...b, views: patch(b.views, id, p).map((v) => (p.is_default && v.id !== id ? { ...v, is_default: false } : v)) }), () => api.patch(`/views/${id}`, p)),
      deleteView: (id: string) => go((b) => ({ ...b, views: without(b.views, id) }), () => api.del(`/views/${id}`).then(() => true)),
      reload: all,
    }
  }, [qc, boardId])
}
export type SchemaActions = ReturnType<typeof useSchemaActions>
