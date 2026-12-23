'use client'
import { useRouter } from 'next/navigation'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import type { Row } from '@/lib/api'
import { useCan, useSave } from '@/lib/data'
import { cn, money } from '@/lib/format'
import { Button, Checkbox, Dialog, FormField, Input, Textarea } from '@/components/ui'
import { useBase } from '@/components/business'
import { useMoveDeal } from './use-pipeline'

const REASONS = ['Price', 'Timing', 'Chose someone else', 'No budget', 'No reply', 'Not a fit']
export type Closing = { deal: Row; stage: Row; position?: number }
/** Moving a deal to a won or lost stage asks for what reporting needs later. */
export function CloseDealDialog({ closing, onDone }: { closing: Closing | null; onDone: () => void }) {
  const move = useMoveDeal(); const project = useSave('projects'); const can = useCan(); const base = useBase(); const router = useRouter(); const [reason, setReason] = useState(''); const [value, setValue] = useState(''); const [make, setMake] = useState(false)
  useEffect(() => { if (closing) { setReason(closing.deal.lost_reason ?? ''); setValue(String(closing.deal.value ?? '')); setMake(false) } }, [closing]); if (!closing) return null
  const { deal, stage, position } = closing, won = stage.kind === 'won', cur = deal.currency ?? base, ok = won ? value !== '' && Number(value) >= 0 : !!reason.trim()
  const submit = async () => {
    if (!ok) return
    try {
      await move.mutateAsync({ id: deal.id, stage_id: stage.id, ...(position !== undefined && { position }), ...(won ? { value: Number(value), lost_reason: null } : { lost_reason: reason.trim() }) })
      if (won && make) { const p = await project.mutateAsync({ name: deal.name, company_id: deal.company_id, contact_id: deal.contact_id, deal_id: deal.id, budget_amount: Number(value) || null, currency: cur, status: 'planned' }); router.push(`/projects/${p.id}`) }
      else toast.success(won ? `Won: ${deal.name}` : 'Marked as lost')
      onDone()
    } catch { /* already shown as a toast */ }
  }
  return <Dialog data-action="crm.close-deal.mark-deal-as-won" open onOpenChange={(v) => !v && onDone()} size="sm" title={won ? 'Mark deal as won' : 'Mark deal as lost'} description={deal.name} footer={<><Button data-action="crm.close-deal.cancel" onClick={onDone}>Cancel</Button><Button data-action="crm.close-deal.mark-as-won" variant="primary" disabled={!ok} loading={move.isPending || project.isPending} onClick={submit}>{won ? 'Mark as won' : 'Mark as lost'}</Button></>}>
    <form className="grid gap-3" onSubmit={(e) => { e.preventDefault(); void submit() }}>{won ? <><FormField label={`Final value (${cur})`} hint={Number(value) !== Number(deal.value ?? 0) ? `Was ${money(deal.value, cur)}` : undefined}>{(p) => <Input data-action="crm.close-deal.final-value" {...p} autoFocus type="number" step="any" min={0} value={value} onChange={(e) => setValue(e.target.value)} />}</FormField>{can('projects', true) && <label className="flex items-center gap-2 text-sm"><Checkbox data-action="crm.close-deal.create-a-project-from-this-deal" checked={make} onChange={setMake} label="Create a project from this deal" />Create a project from this deal</label>}</>
      : <><FormField label="Why was it lost?" required>{(p) => <Textarea data-action="crm.close-deal.why-was-it-lost" {...p} autoFocus rows={2} value={reason} onChange={(e) => setReason(e.target.value)} />}</FormField><div className="flex flex-wrap gap-1.5">{REASONS.map((r) => <button data-action="crm.close-deal.reason" type="button" key={r} data-item={r} aria-pressed={reason === r} onClick={() => setReason(r)} className={cn('pill', reason === r ? 'outline-2 outline-accent' : 'hover:outline hover:outline-line-strong')}>{r}</button>)}</div></>}</form></Dialog>
}
