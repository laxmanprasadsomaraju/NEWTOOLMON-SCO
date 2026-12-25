'use client'
/** A project's status: a built-in one or the organisation's own, picked, made and coloured in place. */
import { Pencil, Plus, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import { useAction, useList, useResource, useSave } from '@/lib/data'
import { HUES, human, STATUS } from '@/lib/format'
import { Swatches } from '@/components/options-form'
import { Cell } from '@/components/records/own-fields'
import { Button, Dialog, IconButton, Input, OptionList, Pill, Popover, Select, StatusPill } from '@/components/ui'

const BASE = ['planned', 'active', 'on_hold', 'completed', 'cancelled']
type Own = { id: string; name: string; color: string; counts_as: string; position: number }
export const useOwnStatuses = () => (useList('project_statuses', { sort: 'position,name', limit: 200 }).data?.data ?? []) as unknown as Own[]
export function ProjectStatus({ row }: { row: Row }) { const own = useOwnStatuses().find((s) => s.id === row.status_id); return own ? <Pill color={own.color} title={`Counts as ${human(own.counts_as).toLowerCase()}`}>{own.name}</Pill> : <StatusPill status={row.status} /> }
export function ProjectStatusCell({ row }: { row: Row }) {
  const can = !!useResource('projects')?.can_write, own = useOwnStatuses(), save = useSave('projects'), make = useSave('project_statuses'), [edit, setEdit] = useState(false); if (!can) return <ProjectStatus row={row} />
  const options = BASE.flatMap((b) => [{ value: b, label: human(b), color: STATUS[b] }, ...own.filter((s) => s.counts_as === b).map((s) => ({ value: s.id, label: s.name, color: s.color }))])
  const pick = (v: string) => save.mutate({ id: row.id, ...(BASE.includes(v) ? { status: v, status_id: null } : { status_id: v }) })
  return <><Cell label={`Status of ${row.name}`} item="status" editor={(close) => <div><OptionList data-action="projects.status.option" search value={[row.status_id ?? row.status]} options={options} onPick={(v) => { pick(v); close() }} onCreate={(name) => make.mutate({ name, color: HUES[own.length % HUES.length]!, counts_as: row.status, position: own.length + 1 }, { onSuccess: (s) => { pick(s.id); close() } })} /><div className="mt-1 border-t border-line pt-1"><Button data-action="projects.status.edit-statuses" size="xs" variant="ghost" icon={Pencil} onClick={() => { close(); setEdit(true) }}>Edit statuses and colours</Button></div></div>}><ProjectStatus row={row} /></Cell>{/* A dialog's clicks still reach the row it was opened from, which would open the project. */}{edit && <span onClick={(e) => e.stopPropagation()} onKeyDown={(e) => e.stopPropagation()}><Statuses onClose={() => setEdit(false)} /></span>}</>
}
function Statuses({ onClose }: { onClose: () => void }) {
  const own = useOwnStatuses(), [rows, setRows] = useState<(Omit<Own, 'position'> & { fresh?: boolean })[]>(() => own.map((s) => ({ ...s }))), set = (id: string, p: Partial<Own>) => setRows(rows.map((r) => (r.id === id ? { ...r, ...p } : r)))
  const save = useAction(async () => {
    const kept = rows.filter((r) => r.name.trim()), body = (r: (typeof rows)[number], i: number) => ({ name: r.name.trim(), color: r.color, counts_as: r.counts_as, position: i + 1 })
    for (const s of own) if (!kept.some((r) => r.id === s.id)) await api.del(`/r/project_statuses/${s.id}`)
    for (const [i, r] of kept.entries()) await (r.fresh ? api.post('/r/project_statuses', body(r, i)) : api.patch(`/r/project_statuses/${r.id}`, body(r, i)))
  }, ['project_statuses', 'projects'])
  return <Dialog data-action="projects.status.dialog" open onOpenChange={onClose} title="Project statuses" footer={<><Button data-action="projects.status.cancel" onClick={onClose}>Cancel</Button><Button data-action="projects.status.save" variant="primary" loading={save.isPending} onClick={() => save.mutate(undefined, { onSuccess: onClose })}>Save statuses</Button></>}><div className="grid gap-3"><p className="text-sm text-ink-2">Yours sit beside the built-in ones: {BASE.map((b) => human(b)).join(', ')}. Each counts as one of them, so reports and alerts stay right.</p>
    {rows.length > 0 && <ul className="grid gap-1.5">{rows.map((r) => <li key={r.id} data-item={r.id} className="flex items-center gap-1.5"><Popover className="w-auto" trigger={<button data-action="projects.status.colour" type="button" aria-label={`Colour of ${r.name || 'new status'}`} className="size-7 shrink-0 rounded-md" style={{ background: r.color }} />}><Swatches value={r.color} onPick={(color) => set(r.id, { color })} /></Popover><Input data-action="projects.status.name" aria-label="Status name" autoFocus={r.fresh} value={r.name} onChange={(e) => set(r.id, { name: e.target.value })} /><Select data-action="projects.status.counts-as" aria-label={`${r.name || 'New status'} counts as`} className="w-40 shrink-0" value={r.counts_as} options={BASE.map((b) => ({ value: b, label: human(b), color: STATUS[b] }))} onChange={(v) => v && set(r.id, { counts_as: v })} /><IconButton data-action="projects.status.remove" label={`Remove ${r.name || 'status'}`} icon={Trash2} onClick={() => setRows(rows.filter((x) => x.id !== r.id))} /></li>)}</ul>}
    <div><Button data-action="projects.status.add" icon={Plus} onClick={() => setRows([...rows, { id: `new-${rows.length}-${Date.now()}`, name: '', color: HUES[rows.length % HUES.length]!, counts_as: 'active', fresh: true }])}>Add status</Button></div></div></Dialog>
}
