'use client'
import Link from 'next/link'
import type { Agreement } from '@/lib/agreements/types'
import { useCan, useList, useRow } from '@/lib/data'
import { Checkbox, FormField, Select } from '@/components/ui'
import { useGrid } from '@/components/finance/hours-grid'

type Kick = { create_project?: boolean; with_tasks?: boolean; with_bookings?: boolean; billing?: 'fixed' | 'time_materials'; maximum?: boolean; template_id?: string | null }
/** The project that starts by itself once everyone has signed, with the same choices as starting it by hand. */
export function StartProject({ a, set }: { a: Agreement; set: (p: { kickoff: Kick }) => void }) {
  const kick = (a.kickoff ?? {}) as Kick, on = kick.create_project === true, can = useCan(), doc = useRow('documents', can('finance') ? a.document_id : null).data
  const own = useGrid(a.document_id, on && can('finance')), from = useGrid(doc?.source_id, own.data?.unit === null), g = own.data?.unit ? own.data : from.data?.unit ? from.data : null, dated = !!g && g.columns.every((c) => c.start_date && c.end_date)
  const plans = useList('templates', { filter: { field: 'kind', op: 'eq', value: 'project' }, limit: 200 }, on), change = (p: Kick) => set({ kickoff: { ...kick, ...p } }), time = kick.billing === 'time_materials'
  const lost = !!kick.template_id && !!plans.data && !plans.data.data.some((x) => x.id === kick.template_id)
  if (doc?.project_id) return <p className="text-sm text-ink-2">{a.status === 'completed' ? 'The quote belongs to' : 'No project will be started, because the quote already belongs to'} <Link data-action="agreements.after-signing.project" className="link" href={`/projects/${doc.project_id}`}>{doc._labels?.project_id ?? 'a project'}</Link>.</p>
  return <div className="grid gap-3"><label className="flex items-center gap-2 text-sm"><Checkbox data-action="agreements.details.create-the-project-from-the-quote" label="Create the project from the quote" checked={on} onChange={(v) => change({ create_project: v, with_tasks: kick.with_tasks ?? true })} />Create the project from the quote</label>
    {on && <div className="grid gap-3 border-l border-line pl-4"><FormField label="How it is billed">{(p) => <Select data-action="agreements.after-signing.billing" {...p} value={kick.billing ?? 'fixed'} options={[{ value: 'fixed', label: 'The price of the quote' }, { value: 'time_materials', label: 'By time worked' }]} onChange={(v) => v && change({ billing: v as Kick['billing'], maximum: v === 'time_materials' })} />}</FormField>
      {time && <label className="flex items-center gap-2 text-sm"><Checkbox data-action="agreements.after-signing.maximum" label="Bill no more than the quote’s total" checked={kick.maximum === true} onChange={(v) => change({ maximum: v })} />Bill no more than the quote’s total</label>}
      {(!!plans.data?.data.length || lost) && <FormField label="Template" error={lost ? 'This template is gone. Choose another, or none.' : undefined} hint="Adds its phases and tasks to those from the quote.">{(p) => <Select data-action="agreements.after-signing.template" {...p} clearable placeholder="No template" value={kick.template_id ?? null} onChange={(v) => change({ template_id: v })} options={(plans.data?.data ?? []).map((x) => ({ value: x.id, label: x.name }))} />}</FormField>}
      {((g && can('resourcing', true)) || kick.with_bookings) && <label className="flex items-center gap-2 text-sm"><Checkbox data-action="agreements.after-signing.book" label="Book the planned hours" checked={kick.with_bookings === true} disabled={!dated && !kick.with_bookings} onChange={(v) => change({ with_bookings: v })} />{dated ? 'Book the planned hours' : 'Booking the hours needs a first and last day for every phase'}</label>}
      <label className="flex items-center gap-2 text-sm"><Checkbox data-action="agreements.after-signing.tasks" label="Create a board with a task per line" checked={kick.with_tasks === true} onChange={(v) => change({ with_tasks: v })} />Create a board with a task per line</label></div>}</div>
}
