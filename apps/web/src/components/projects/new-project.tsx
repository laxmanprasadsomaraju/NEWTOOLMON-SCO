'use client'
import { useRouter } from 'next/navigation'
import { useEffect, useState } from 'react'
import { api, ApiError, type Row } from '@/lib/api'
import { useAction, useList, useMe, useResource } from '@/lib/data'
import { human, iso } from '@/lib/format'
import { phasesFrom, type TemplatePhase } from '@/lib/project-template'
import { Button, Checkbox, Dialog, FormField, Select } from '@/components/ui'
import { FieldInput } from '@/components/records'

const FIELDS = ['name', 'company_id', 'manager_id', 'billing', 'currency', 'start_date', 'due_date', 'budget_hours', 'budget_amount']
const LABELS: Record<string, string> = { company_id: 'Client', manager_id: 'Manager', due_date: 'Due' }
/** Creates a board with one group per phase and links it to the project. */
export async function createBoard(project: Row, phases: TemplatePhase[] = []): Promise<Row> {
  const ws = await api.get<{ data: Row[] }>('/r/workspaces?limit=1'); if (!ws.data[0]) throw new Error('Create a workspace first, then connect a board')
  const b = await api.post<Row & { board?: Row }>('/boards', { name: project.name, workspace_id: ws.data[0].id }); const board = b.board ?? b
  for (const p of phases.filter((x) => x.name?.trim())) { const g = await api.post<Row>(`/boards/${board.id}/groups`, { name: p.name }); for (const t of p.tasks ?? []) if (t.name?.trim()) await api.post(`/boards/${board.id}/items`, { name: t.name, group_id: g.id }) }
  await api.patch(`/r/projects/${project.id}`, { board_id: board.id }); return board
}
export function NewProject({ open, onOpenChange, defaults }: { open: boolean; onOpenChange: (v: boolean) => void; defaults?: Record<string, unknown> }) {
  const router = useRouter(); const res = useResource('projects'); const me = useMe().data; const tpls = useList('templates', { filter: { field: 'kind', op: 'eq', value: 'project' }, limit: 200 }, open); const [v, setV] = useState<Record<string, unknown>>({}); const [tpl, setTpl] = useState<string | null>(null); const [board, setBoard] = useState(true); const [half, setHalf] = useState<string | null>(null)
  useEffect(() => { if (open) { setV({ billing: 'time_materials', currency: me?.org.base_currency, start_date: iso(new Date()), manager_id: me?.user.id, ...defaults }); setTpl(null); setHalf(null); go.reset() } }, [open]) // eslint-disable-line react-hooks/exhaustive-deps
  const phases = ((tpls.data?.data.find((t) => t.id === tpl)?.content as { phases?: TemplatePhase[] } | undefined)?.phases ?? [])
  const go = useAction(async () => {
    const { _labels: _l, ...body } = v; const p = await api.post<Row>('/r/projects', Object.fromEntries(Object.entries(body).filter(([, x]) => x !== null && x !== undefined && x !== '')))
    // From here on the project exists, so a failure must lead to it rather than invite a second one.
    try { for (const ph of phasesFrom(phases, (v.start_date as string) || null)) await api.post('/r/project_phases', { ...ph, project_id: p.id }); if (board) await createBoard(p, phases) } catch (e) { setHalf(p.id); throw new Error(`The project was created, but not everything from the template: ${e instanceof Error ? e.message : 'unknown error'}`) }
    return p
  }, ['projects', 'project_phases', 'boards'], true)
  const err = go.error instanceof ApiError ? go.error : null; const submit = () => { if (half) return router.push(`/projects/${half}`); if (String(v.name ?? '').trim() && !go.isPending) go.mutate(undefined, { onSuccess: (p) => { onOpenChange(false); router.push(`/projects/${p.id}`) } }) }
  return <Dialog data-action="projects.new-project.new-project" open={open} onOpenChange={onOpenChange} title="New project" footer={<><Button data-action="projects.new-project.cancel" onClick={() => onOpenChange(false)}>Cancel</Button><Button data-action="projects.new-project.open-project" variant="primary" disabled={!String(v.name ?? '').trim()} loading={go.isPending} onClick={submit}>{half ? 'Open project' : 'Create project'}</Button></>}><form className="grid gap-3 sm:grid-cols-2" onSubmit={(e) => { e.preventDefault(); submit() }}>{go.error && !FIELDS.includes(err?.field ?? '') && <p role="alert" className="rounded-md bg-danger-soft px-3 py-2 text-sm text-danger sm:col-span-2">{go.error.message}</p>}
    {!!tpls.data?.data.length && <FormField className="sm:col-span-2" label="Template" hint={phases.length ? `Adds ${phases.length} ${phases.length === 1 ? 'phase' : 'phases'}: ${phases.map((p) => p.name).join(', ')}` : undefined}>{(p) => <Select data-action="projects.new-project.template" {...p} clearable placeholder="Start empty" value={tpl} onChange={setTpl} options={tpls.data!.data.map((t) => ({ value: t.id, label: t.name }))} />}</FormField>}
    {FIELDS.map((n) => { const f = res?.fields.find((x) => x.name === n); return f && <FormField key={n} className={n === 'name' ? 'sm:col-span-2' : ''} label={LABELS[n] ?? human(n)} required={f.required} error={err?.field === n ? err.message : undefined}>{(p) => <FieldInput {...p} field={f} value={v[n]} onChange={(x) => setV((s) => ({ ...s, [n]: x }))} />}</FormField> })}
    <label className="flex items-center gap-2 text-sm sm:col-span-2"><Checkbox data-action="projects.new-project.create-a-board-for-the-tasks" checked={board} onChange={setBoard} label="Create a board for the tasks" />Create a board for the tasks</label><button data-action="projects.new-project.submit" type="submit" className="hidden" /></form></Dialog>
}
