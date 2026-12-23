'use client'
import { useQuery } from '@tanstack/react-query'
import { api, type Row } from './api'
import { useSchema, type Resource } from './data'
import { human, STATUS } from './format'
export type FieldKind = 'text' | 'number' | 'date' | 'bool' | 'option' | 'user' | 'ref' | 'list'
export type FieldDef = { key: string; label: string; kind: FieldKind; options?: { value: string; label: string; color?: string }[]; of?: string; format?: string }
export type BoardDef = { board: Row; columns: { id: string; key: string; name: string; type: string; scope?: string; settings: Record<string, any> }[]; groups: Row[] } // eslint-disable-line @typescript-eslint/no-explicit-any

export const resourceFields = (r: Resource): FieldDef[] => [...r.fields.flatMap((f): FieldDef[] => {
  const o = { key: f.name, label: human(f.name) }
  switch (f.type) {
    case 'int': case 'num': return [{ ...o, kind: 'number', format: f.name === 'minutes' ? 'minutes' : 'number' }]
    case 'money': return [{ ...o, kind: 'number', format: 'money' }]; case 'pct': return [{ ...o, kind: 'number', format: 'percent' }]
    case 'date': case 'datetime': return [{ ...o, kind: 'date' }]; case 'bool': return [{ ...o, kind: 'bool' }]; case 'tags': return [{ ...o, kind: 'list' }]
    case 'enum': return [{ ...o, kind: 'option', options: (f.of as string[]).map((v) => ({ value: v, label: human(v), color: STATUS[v] })) }]
    case 'ref': return [f.of === 'users' ? { ...o, kind: 'user' } : { ...o, kind: 'ref', of: f.of as string }]
    case 'text': case 'long': return [{ ...o, kind: 'text' }]
    default: return []
  }
}), { key: 'created_at', label: 'Created', kind: 'date' }, { key: 'created_by', label: 'Created by', kind: 'user' }]

export function boardFields(b: BoardDef): FieldDef[] {
  const cols = b.columns.flatMap((c): FieldDef[] => {
    const o = { key: c.key, label: c.name }, options = (c.settings?.options ?? []).map((x: { id: string; label: string; color?: string }) => ({ value: x.id, label: x.label, color: x.color }))
    if (['status', 'dropdown'].includes(c.type)) return [{ ...o, kind: 'option', options }]
    if (c.type === 'tags') return [{ ...o, kind: options.length ? 'option' : 'list', options }]
    if (c.type === 'people') return [{ ...o, kind: 'user' }]
    if (['number', 'rating', 'progress', 'auto_number', 'formula', 'rollup'].includes(c.type)) return [{ ...o, kind: 'number', format: c.settings?.unit === '%' || c.type === 'progress' ? 'percent' : 'number' }]
    if (c.type === 'time_tracking') return [{ ...o, kind: 'number', format: 'minutes' }]
    if (['date', 'timeline', 'week', 'created_log', 'updated_log'].includes(c.type)) return [{ ...o, kind: 'date' }]
    if (c.type === 'checkbox') return [{ ...o, kind: 'bool' }]
    return ['text', 'long_text', 'link', 'email', 'phone', 'country', 'item_id'].includes(c.type) ? [{ ...o, kind: 'text' }] : []
  })
  return [{ key: 'name', label: b.board.item_name ? human(String(b.board.item_name)) : 'Name', kind: 'text' }, { key: 'group_id', label: 'Group', kind: 'option', options: b.groups.map((g) => ({ value: g.id, label: g.name, color: g.color })) }, ...cols, { key: 'created_at', label: 'Created', kind: 'date' }, { key: 'updated_at', label: 'Updated', kind: 'date' }, { key: 'created_by', label: 'Created by', kind: 'user' }]
}
/** Tasks wherever they live: what every board has, under one name. */
const TASKS: FieldDef[] = [{ key: 'name', label: 'Name', kind: 'text' }, { key: 'board_id', label: 'Board', kind: 'ref', of: 'boards' }, { key: 'project_id', label: 'Project', kind: 'ref', of: 'projects' }, { key: 'status', label: 'Status', kind: 'text' }, { key: 'done', label: 'Done', kind: 'bool' }, { key: 'overdue', label: 'Overdue', kind: 'bool' }, { key: 'assignee', label: 'Person', kind: 'user' }, { key: 'due', label: 'Due', kind: 'date' }, { key: 'created_at', label: 'Created', kind: 'date' }, { key: 'updated_at', label: 'Updated', kind: 'date' }, { key: 'created_by', label: 'Created by', kind: 'user' }]
export const boardIdOf = (source?: string | null) => (source?.startsWith('board:') ? source.slice(6) : null)
export const useBoardDef = (id?: string | null) => useQuery({ queryKey: [`board`, id, 'def'], queryFn: () => api.get<BoardDef>(`/boards/${id}`), enabled: !!id, staleTime: 60_000 })
/** Fields of a query source: `board:<id>` or a resource key. */
export function useFields(source?: string | null): FieldDef[] { const b = useBoardDef(boardIdOf(source)), r = useSchema().data?.resources.find((x) => x.key === source); return source === 'tasks' ? TASKS : b.data ? boardFields(b.data) : r ? resourceFields(r) : [] }
