'use client'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import { useAction } from '@/lib/data'
import { goalProgress, elapsed, krProgress, suggestStatus } from '@/lib/goals'
import { isLive } from '@/lib/live-kr'
import { human, pct } from '@/lib/format'
import { Button, Checkbox, Dialog, FormField, Input, Select, Textarea } from '@/components/ui'
import { GOAL_STATUS, type GoalData } from './data'
import { useKrText } from './parts'
/** One pass over a goal: new values, a status, and a note that lands in its comments. */
export function CheckIn({ goal, data, close }: { goal: Row; data: GoalData; close: () => void }) {
  const krs = data.krs.get(goal.id) ?? [], text = useKrText(), manual = krs.filter((k) => !isLive(k)), [vals, setVals] = useState<Record<string, string>>(() => Object.fromEntries(manual.map((k) => [k.id, String(k.current_value ?? 0)]))), [note, setNote] = useState(''), [picked, setPicked] = useState<string | null>(null)
  const preview = new Map(data.krs).set(goal.id, krs.map((k) => (k.id in vals ? { ...k, current_value: Number(vals[k.id] || 0) } : k))), node = data.nodes.get(goal.id), p = node ? goalProgress({ ...node, row: { ...goal, status: 'on_track' } }, preview, data.live) : null, hint = suggestStatus(p, elapsed(goal.start_date, goal.due_date)), status = picked ?? goal.status
  const go = useAction(async () => {
    const moved = manual.filter((k) => vals[k.id] !== '' && Number(vals[k.id]) !== Number(k.current_value ?? 0)); if (moved.length) await api.post('/r/key_results/bulk', { update: moved.map((k) => ({ id: k.id, current_value: Number(vals[k.id]) })) })
    if (status !== goal.status) await api.patch(`/r/goals/${goal.id}`, { status })
    const lines = [...moved.map((k) => `${k.name}: ${text(k, k.current_value)} to ${text(k, Number(vals[k.id]))}`), ...(status !== goal.status ? [`Status: ${human(status)}`] : [])]; if (note.trim() || lines.length) { const paras = [...note.trim().split(/\n+/), ...lines].filter(Boolean); await api.post('/updates', { object_type: 'goal', object_id: goal.id, body: { type: 'doc', content: paras.map((t) => ({ type: 'paragraph', content: [{ type: 'text', text: t }] })) }, body_text: paras.join('\n'), mentions: [] }) }
  }, ['goals', 'key_results', 'updates'], true)
  return <Dialog data-action="goals.check-in.check-in-on" open onOpenChange={close} title={`Check in on “${goal.name}”`} footer={<><Button data-action="goals.check-in.cancel" onClick={close}>Cancel</Button><Button data-action="goals.check-in.save-check-in" variant="primary" loading={go.isPending} onClick={() => go.mutate(undefined, { onSuccess: close })}>Save check-in</Button></>}><div className="grid gap-4">{go.error && <p role="alert" className="text-sm text-danger">{go.error.message}</p>}
    {krs.map((k) => <div key={k.id} data-item={k.id} className="grid grid-cols-[minmax(0,1fr)_9rem] items-center gap-3 text-sm"><label htmlFor={`kr-${k.id}`} className="min-w-0"><span className="block truncate font-medium">{k.name}</span><span className="text-xs text-ink-3">{k.kind === 'boolean' ? 'Done or not' : `Target ${text(k, k.target_value)}`} · {pct(krProgress(k, k.id in vals ? Number(vals[k.id] || 0) : data.live(k)) * 100, 0)}</span></label>{isLive(k) ? <span className="text-right text-ink-2">{text(k, data.live(k) ?? k.current_value)}<span className="block text-xs text-ink-3">Updates itself</span></span> : k.kind === 'boolean' ? <span className="flex justify-end"><Checkbox data-action="goals.check-in.is-done" label={`${k.name} is done`} checked={Number(vals[k.id]) >= 1} onChange={(c) => setVals({ ...vals, [k.id]: c ? '1' : '0' })} /></span> : <Input data-action="goals.check-in.vals" id={`kr-${k.id}`} type="number" step="any" value={vals[k.id]} onChange={(e) => setVals({ ...vals, [k.id]: e.target.value })} />}</div>)}
    <FormField label="Status" hint={hint && hint !== status ? <>The numbers suggest {human(hint).toLowerCase()}. <Button data-action="goals.check-in.status" variant="link" onClick={() => setPicked(hint)}>Use that</Button></> : undefined}>{(x) => <Select data-action="goals.check-in.status-2" {...x} value={status} options={GOAL_STATUS} onChange={(s) => s && setPicked(s)} />}</FormField><FormField label="Note">{(x) => <Textarea data-action="goals.check-in.note" {...x} rows={4} value={note} placeholder="What changed, and what happens next?" onChange={(e) => setNote(e.target.value)} />}</FormField></div></Dialog>
}
