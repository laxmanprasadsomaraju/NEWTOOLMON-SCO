'use client'
import { useMemo, useState } from 'react'
import { asGroup, both, clean, countConds, filterable, personFilter, resolveMe } from '@/lib/boards/filters'
import type { Column, View, ViewSettings } from '@/lib/boards/types'
import { useBoard, type ItemQuery } from './context'
import { useSchemaActions } from './schema'

/**
 * A view's settings plus what this person has changed but not saved. Filters, sorting and grouping stay private
 * until "Save to view"; layout (widths, card fields, date column) saves itself when the person may change the view.
 */
export function useViewState(view: View) {
  const b = useBoard(), { updateView } = useSchemaActions(), [drafts, setDrafts] = useState<Record<string, ViewSettings>>({}), [q, setQ] = useState(''), [people, setPeople] = useState<string[]>([]), [sprint, setSprint] = useState<string | null>(null), draft = drafts[view.id]
  const mine = view.personal && view.created_by === b.me, canSave = !view.id.startsWith('new') && !b.shared && (mine || (b.can.structure && (!view.locked || b.can.manage)))
  const s = useMemo((): ViewSettings => ({ ...view.settings, ...draft }), [view.settings, draft]), setDraft = (d: ViewSettings | undefined) => setDrafts((all) => { const n = { ...all }; if (d) n[view.id] = d; else delete n[view.id]; return n })
  const columns = useMemo(() => { const order = s.column_order ?? [], rank = new Map(order.map((k, i) => [k, i])); return [...b.columns].sort((x, y) => (rank.get(x.key) ?? order.length + b.columns.indexOf(x)) - (rank.get(y.key) ?? order.length + b.columns.indexOf(y))) }, [b.columns, s.column_order])
  const hidden = useMemo(() => new Set(s.hidden_columns ?? []), [s.hidden_columns])
  const query = useMemo((): ItemQuery => {
    const fields = new Set([...filterable(b.columns).map((c) => c.key), 'group_id', 'parent_id']), filter = both(clean(s.filter, fields), personFilter(people, b.columns), sprint ? { field: 'sprint_id', op: 'eq', value: sprint } : undefined), sort = (s.sort ?? []).filter((x) => fields.has(x.field))
    return { ...(countConds(filter) ? { filter: b.me ? resolveMe(filter, b.me) : filter } : {}), ...(sort.length ? { sort } : {}), ...(q.trim() ? { q: q.trim() } : {}) }
  }, [s.filter, s.sort, people, sprint, q, b.columns, b.me])
  return {
    view, s, columns, visible: useMemo((): Column[] => columns.filter((c) => !hidden.has(c.key)), [columns, hidden]), hidden, query, q, setQ, people, setPeople, sprint, setSprint, canSave, dirty: !!draft && Object.keys(draft).length > 0,
    filters: countConds(clean(asGroup(s.filter))),
    /** Private change, kept until saved or reset. */
    set: (p: ViewSettings) => setDraft({ ...draft, ...p }),
    /** Layout change: saved straight away when allowed. */
    keep: (p: ViewSettings) => { if (canSave) void updateView(view.id, { settings: { ...view.settings, ...p } }); else setDraft({ ...draft, ...p }) },
    reset: () => setDraft(undefined),
    save: async () => { if (await updateView(view.id, { settings: { ...view.settings, ...draft } })) setDraft(undefined) },
  }
}
export type ViewState = ReturnType<typeof useViewState>
/** The column a view uses: the configured one if it still exists, otherwise the first that fits. */
export const pickColumn = (columns: Column[], key: string | undefined | null, ok: (c: Column) => boolean) => columns.find((c) => c.key === key && ok(c)) ?? columns.find(ok)
