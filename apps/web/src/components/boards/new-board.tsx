'use client'
import { useQuery } from '@tanstack/react-query'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import { useAction, useList } from '@/lib/data'
import { cn } from '@/lib/format'
import { Button, Dialog, FormField, Input, Select } from '@/components/ui'
import { Icon } from '@/components/icon'
type Tpl = { key: string; name: string; description: string; category: string; icon: string }
export function NewBoardDialog({ open, onOpenChange, workspaceId }: { open: boolean; onOpenChange: (v: boolean) => void; workspaceId?: string }) {
  const router = useRouter(); const ws = useList('workspaces', { limit: 200 }, open); const tpls = useQuery({ queryKey: ['board-templates'], queryFn: () => api.get<{ data: Tpl[] }>('/board-templates').then((r) => r.data), enabled: open }); const [name, setName] = useState(''); const [w, setW] = useState<string | null>(null); const [t, setT] = useState<string | null>(null)
  const space = w ?? workspaceId ?? ws.data?.data[0]?.id; const make = useAction((b: object) => api.post<{ board?: Row } & Row>('/boards', b), ['boards'], true)
  const submit = () => make.mutate({ name: name.trim() || tpls.data?.find((x) => x.key === t)?.name || 'New board', workspace_id: space, template: t ?? undefined }, { onSuccess: (r) => { onOpenChange(false); setName(''); setT(null); router.push(`/boards/${r.board?.id ?? r.id}`) } })
  return <Dialog data-action="boards.new-board.new-board" open={open} onOpenChange={onOpenChange} title="New board" size="lg" footer={<><Button data-action="boards.new-board.cancel" onClick={() => onOpenChange(false)}>Cancel</Button><Button data-action="boards.new-board.create-board" variant="primary" loading={make.isPending} disabled={!space} onClick={submit}>Create board</Button></>}>
    <form onSubmit={(e) => { e.preventDefault(); submit() }} className="grid gap-4 sm:grid-cols-2"><FormField label="Name" error={make.error?.message}>{(p) => <Input data-action="boards.new-board.name" {...p} autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="Website relaunch" />}</FormField><FormField label="Workspace">{(p) => <Select data-action="boards.new-board.workspace" {...p} value={space} onChange={setW} options={(ws.data?.data ?? []).map((x) => ({ value: x.id, label: x.name }))} />}</FormField></form>
    <h3 className="mt-5 mb-2 text-sm">Start from</h3><div role="radiogroup" aria-label="Template" className="grid grid-cols-2 gap-2 sm:grid-cols-3">{[{ key: '', name: 'Blank', description: 'Status, person and date', icon: 'plus', category: '' }, ...(tpls.data ?? [])].map((x) => <button data-action="boards.new-board.open-name" key={x.key} data-item={x.key} role="radio" aria-checked={(t ?? '') === x.key} onClick={() => setT(x.key || null)} className={cn('flex items-start gap-2.5 rounded-lg border p-2.5 text-left', (t ?? '') === x.key ? 'border-accent bg-accent-soft' : 'border-line hover:bg-hover')}><Icon name={x.icon} className="mt-0.5 size-4 shrink-0 text-accent" /><span className="min-w-0"><span className="block truncate text-sm font-medium">{x.name}</span><span className="line-clamp-2 text-xs text-ink-2">{x.description}</span></span></button>)}</div></Dialog>
}
