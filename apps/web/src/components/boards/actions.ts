'use client'
/** Every change to board items goes through here: optimistic, undoable, and serialised per item. */
import { useQueryClient, type QueryClient } from '@tanstack/react-query'
import { useMemo } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import type { Placed } from '@/lib/boards/order'
import { addLabels, addLocal, dropLocal, hide, keepFresh, pend, show, type Patch } from '@/lib/boards/overlay'
import type { Cells, Item } from '@/lib/boards/types'
import { UndoStack } from '@/lib/boards/undo'

const stacks = new Map<string, UndoStack>()
const stackFor = (board: string) => { let s = stacks.get(board); if (!s) stacks.set(board, (s = new UndoStack())); return s }
/** Two quick edits to one item must reach the server in the order they were made. */
const queues = new Map<string, Promise<unknown>>()
function enqueue<T>(id: string, fn: () => Promise<T>): Promise<T> {
  const p = (queues.get(id) ?? Promise.resolve()).catch(() => {}).then(fn); queues.set(id, p)
  void p.catch(() => {}).finally(() => { if (queues.get(id) === p) queues.delete(id) }); return p
}
const text = (e: unknown) => (e instanceof Error ? e.message : 'That change was not saved')
const fail = (e: unknown) => { toast.error(text(e)) }
/** The values an edit is about to overwrite, as the patch that puts them back. */
function inverse(i: Item, p: Patch): Patch {
  const o: Record<string, unknown> = {}; for (const k of Object.keys(p)) if (k !== 'cells') o[k] = i[k as 'name'] ?? null
  if (p.cells) o.cells = Object.fromEntries(Object.keys(p.cells).map((k) => [k, i.cells[k] ?? null])); return o as Patch
}
export type Edit = { item: Item; patch: Patch }
export type NewItem = { name: string; group_id?: string | null; parent_id?: string | null; cells?: Cells; position?: number }
type Move = Placed & { group_id: string | null }

export function makeActions(qc: QueryClient, boardId: string) {
  const stack = stackFor(boardId), refresh = () => Promise.all(['item', 'my-work'].map((k) => qc.invalidateQueries({ queryKey: [k] })).concat(qc.invalidateQueries({ queryKey: ['board', boardId] })))
  const batch = <T,>(ids: string[], action: string, patch?: object) => api.post<T>('/items/batch', { ids, action, patch })
  async function updateMany(ids: string[], patch: Patch) { const r = await batch<{ data?: Item[] } | undefined>(ids, 'update', patch); if (r?.data?.length) keepFresh(r.data); else await refresh() }
  /** Identical patches travel as one batch, so filling 500 cells is one request. */
  async function send(edits: { id: string; patch: Patch }[]) {
    const settle = pend(edits), same = new Map<string, { ids: string[]; patch: Patch }>(), jobs: (() => Promise<unknown>)[] = []
    for (const e of edits) { const k = JSON.stringify(e.patch), g = same.get(k); if (g) g.ids.push(e.id); else same.set(k, { ids: [e.id], patch: e.patch }) }
    for (const { ids, patch } of same.values()) if (ids.length > 2) for (let i = 0; i < ids.length; i += 500) jobs.push(() => updateMany(ids.slice(i, i + 500), patch)); else for (const id of ids) jobs.push(() => enqueue(id, () => api.patch<Item>(`/items/${id}`, patch).then((r) => keepFresh([r]))))
    const errors: unknown[] = []; let next = 0
    const worker = async () => { while (next < jobs.length) await jobs[next++]!().catch((e) => errors.push(e)) }
    try { await Promise.all(Array.from({ length: Math.min(6, jobs.length) }, worker)) } finally { settle() }
    if (errors.length) { void refresh(); throw jobs.length === 1 ? errors[0] : new Error(`${errors.length} of ${jobs.length} changes were not saved. ${text(errors[0])}`) }
  }
  async function edit(edits: Edit[], label = 'Edit') {
    if (!edits.length) return true
    const back = edits.map((e) => ({ id: e.item.id, patch: inverse(e.item, e.patch) })), fwd = edits.map((e) => ({ id: e.item.id, patch: e.patch }))
    try { await send(fwd); stack.push({ label, undo: () => send(back), redo: () => send(fwd) }); return true } catch (e) { fail(e); return false }
  }
  async function step(dir: 'undo' | 'redo') { try { const l = await stack[dir](); if (l) toast(`${dir === 'undo' ? 'Undid' : 'Redid'}: ${l.charAt(0).toLowerCase()}${l.slice(1)}`, { duration: 1800 }) } catch (e) { fail(e); void refresh() } }
  const undo = () => step('undo'), count = (n: number, verb: string) => (n === 1 ? `Item ${verb}` : `${n} items ${verb}`)
  async function vanish(ids: string[], action: 'delete' | 'archive', words: string) {
    hide(ids)
    try {
      await batch(ids, action); void refresh()
      stack.push({ label: words, undo: async () => { await batch(ids, 'restore'); show(ids); await refresh() }, redo: async () => { hide(ids); await batch(ids, action); void refresh() } })
      toast(words, { action: { label: 'Undo', onClick: () => void undo() } }); return true
    } catch (e) { show(ids); fail(e); return false }
  }
  /** The overlay stays until the refetch lands, so dropped rows never jump back. */
  async function sendOrder(rows: Move[]) { const settle = pend(rows.map(({ id, position, group_id }) => ({ id, patch: { position, group_id } }))); try { await api.post(`/boards/${boardId}/reorder`, { items: rows }); await refresh() } finally { settle() } }
  return {
    refresh, edit, undo, redo: () => step('redo'),
    set: (item: Item, key: string, value: unknown) => edit([{ item, patch: { cells: { [key]: value ?? null } } }], 'Cell change'),
    async create(n: NewItem): Promise<Item | null> {
      const now = new Date().toISOString(), id = `tmp-${Math.random().toString(36).slice(2)}`
      addLocal({ id, board_id: boardId, group_id: n.group_id ?? null, parent_id: n.parent_id ?? null, name: n.name, key: '', seq: Number.MAX_SAFE_INTEGER, cells: n.cells ?? {}, computed: {}, position: n.position ?? Number.MAX_SAFE_INTEGER, version: 0, update_count: 0, file_count: 0, subitem_count: 0, created_at: now, created_by: null, updated_at: now })
      try {
        const r = await api.post<Item>(`/boards/${boardId}/items`, n); addLocal(r); dropLocal(id); addLabels(r.labels); void refresh()
        stack.push({ label: 'New item', undo: async () => { hide([r.id]); await batch([r.id], 'delete'); await refresh() }, redo: async () => { await batch([r.id], 'restore'); show([r.id]); await refresh() } }); return r
      } catch (e) { dropLocal(id); fail(e); return null }
    },
    remove: (ids: string[]) => vanish(ids, 'delete', count(ids.length, 'moved to trash')),
    archive: (ids: string[]) => vanish(ids, 'archive', count(ids.length, 'archived')),
    async duplicate(ids: string[]) { try { if (ids.length === 1) await api.post(`/items/${ids[0]}/duplicate`); else await batch(ids, 'duplicate'); toast(count(ids.length, 'duplicated')); await refresh() } catch (e) { fail(e) } },
    async moveToBoard(ids: string[], board: string, group: string, map?: Record<string, string>) {
      hide(ids)
      try { if (ids.length === 1 || map) for (const id of ids) await api.post(`/items/${id}/move`, { board_id: board, group_id: group, map }); else await batch(ids, 'move', { board_id: board, group_id: group }); toast(count(ids.length, 'moved')); return true } catch (e) { fail(e); return false } finally { await refresh(); show(ids) }
    },
    async reorder(moved: Move[], before: Item[]) {
      const old = new Map(before.map((i) => [i.id, i])), back = moved.flatMap((m) => { const o = old.get(m.id); return o ? [{ id: o.id, position: o.position, group_id: o.group_id }] : [] })
      try { await sendOrder(moved); stack.push({ label: 'Move', undo: () => sendOrder(back), redo: () => sendOrder(moved) }) } catch (e) { fail(e) }
    },
    async timer(item: Item, on: boolean) { try { await api.post(`/items/${item.id}/timer/${on ? 'start' : 'stop'}`); await Promise.all([refresh(), qc.invalidateQueries({ queryKey: ['time_entries'] })]) } catch (e) { fail(e) } },
    async press(item: Item, column: string) { try { await api.post(`/items/${item.id}/buttons/${column}/click`); toast('Button pressed'); await refresh() } catch (e) { fail(e) } },
  }
}
export type Actions = ReturnType<typeof makeActions>
export function useActions(boardId: string): Actions { const qc = useQueryClient(); return useMemo(() => makeActions(qc, boardId), [qc, boardId]) }
