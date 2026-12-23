'use client'
import { useSchema } from '@/lib/data'
import { useBoards } from '@/components/shell'
import { Icon } from '@/components/icon'
import { Select } from '@/components/ui'
/** Tables that only make sense inside their parent record. */
const INNER = new Set(['favorites', 'widgets', 'saved_reports', 'templates', 'custom_fields', 'link_types', 'object_types', 'metrics', 'folders', 'tags', 'exchange_rates'])
export function SourcePicker({ value, onChange, id, rows }: { /** Only what can be listed row by row. */ rows?: boolean; value?: string | null; onChange: (v: string | null) => void; id?: string }) {
  const boards = useBoards().data ?? [], res = (useSchema().data?.resources ?? []).filter((r) => !INNER.has(r.key))
  return <Select data-action="source-picker.data-source" id={id} aria-label={id ? undefined : 'Data source'} placeholder="A board or a kind of record" value={value} onChange={onChange} options={[...(rows ? [] : [{ value: 'tasks', label: 'Tasks on every board', icon: <Icon name="circle-check-big" className="size-4 text-ink-3" /> }]), ...boards.map((b) => ({ value: `board:${b.id}`, label: b.name, hint: 'Board', icon: <Icon name={b.icon} color={b.color} /> })), ...res.map((r) => ({ value: r.key, label: r.label, icon: <Icon name={r.icon} className="size-4 text-ink-3" /> }))]} />
}
export const BoardPicker = ({ value, onChange, id }: { value?: string | null; onChange: (v: string | null) => void; id?: string }) => { const boards = useBoards().data ?? []; return <Select data-action="source-picker.board" id={id} aria-label={id ? undefined : 'Board'} placeholder="Choose a board" value={value} onChange={onChange} options={boards.map((b) => ({ value: b.id, label: b.name, icon: <Icon name={b.icon} color={b.color} /> }))} /> }
