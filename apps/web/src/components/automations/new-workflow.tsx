'use client'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import { api } from '@/lib/api'
import { useAction, useMe } from '@/lib/data'
import type { FlowCatalog, Template, Workflow } from '@/lib/workflow'
import { BoardPicker } from '@/components/source-picker'
import { Button, Dialog, FormField, Input } from '@/components/ui'
/** Whether a template needs a board to stand on, may have one, or never does. */
export const boardNeed = (t: Template | null, c: FlowCatalog): 'must' | 'may' | 'none' => { if (!t) return 'may'; const s = t.definition.triggers.map((x) => c.triggers.find((y) => y.type === x.type)?.scope); return s.includes('board') ? 'must' : s.includes('global') ? 'none' : 'may' }
/** Names a workflow and says where it lives; the builder opens on the draft. */
export function NewWorkflow({ template, catalog, boardId, onClose }: { template: Template | null; catalog: FlowCatalog; boardId?: string; onClose: () => void }) {
  const router = useRouter(), role = useMe().data?.role, manages = role === 'owner' || role === 'admin' || role === 'manager', [name, setName] = useState(template?.name ?? ''), [board, setBoard] = useState<string | null>(boardId ?? null), need = boardNeed(template, catalog)
  const make = useAction(() => api.post<Workflow>('/automations', { name: name.trim(), kind: 'workflow', board_id: need === 'none' ? undefined : board ?? undefined, template: template?.key }), ['automations'], true), blocked = need !== 'must' && !manages && !board
  return <Dialog data-action="automations.new-workflow.new-workflow" open onOpenChange={onClose} title={template?.name ?? 'New workflow'} description={template?.description} footer={<><Button data-action="automations.new-workflow.cancel" onClick={onClose}>Cancel</Button><Button data-action="automations.new-workflow.open-the-builder" variant="primary" loading={make.isPending} disabled={!name.trim() || (need === 'must' && !board) || blocked} onClick={() => make.mutate(undefined, { onSuccess: (w) => router.push(`/automations/${w.id}`) })}>Open the builder</Button></>}><div className="grid gap-4"><FormField label="Name" required>{(p) => <Input data-action="automations.new-workflow.name" {...p} autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="What does it take care of?" />}</FormField>
    {need !== 'none' && !boardId && <FormField label="Board" required={need === 'must' || !manages} hint={need === 'must' || !manages ? undefined : 'Leave it out for deals, invoices, projects and other records.'}>{(p) => <span className="flex gap-2"><span className="min-w-0 flex-1"><BoardPicker {...p} value={board} onChange={setBoard} /></span>{board && <Button data-action="automations.new-workflow.board" onClick={() => setBoard(null)}>Clear</Button>}</span>}</FormField>}
    {need === 'none' && !manages && <p className="text-sm text-ink-2">This one works across the organisation, so a manager has to set it up.</p>}{make.error && <p role="alert" className="text-sm text-danger">{make.error.message}</p>}<p className="text-sm text-ink-2">It starts as a draft and does nothing until you publish it.</p></div></Dialog>
}
