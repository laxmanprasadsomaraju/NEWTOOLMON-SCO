'use client'
import { Plus } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import { api, type Row } from '@/lib/api'
import { useAction, useCan } from '@/lib/data'
import { cn } from '@/lib/format'
import { Icon } from '@/components/icon'
import { RecordTable } from '@/components/records'
import { Button, Dialog, FormField, Input, PageFrame, Select, UserAvatar } from '@/components/ui'
import { STARTERS } from './starters'
export function DashboardList() {
  const router = useRouter(), can = useCan(), [open, setOpen] = useState(false), [name, setName] = useState(''), [pick, setPick] = useState('blank'), [vis, setVis] = useState('main'); const start = STARTERS.find((s) => s.key === pick)!
  const make = useAction(async () => { const d = await api.post<Row>('/r/dashboards', { name: name.trim() || (pick === 'blank' ? 'New dashboard' : start.name), visibility: vis }); if (start.widgets.length) await api.post('/r/widgets/bulk', { create: start.widgets.map((w) => ({ ...w, dashboard_id: d.id })) }); return d }, ['dashboards'], true)
  const go = () => make.mutate(undefined, { onSuccess: (d) => router.push(`/dashboards/${d.id}`) })
  return <PageFrame title="Dashboards" actions={can('work', true) && <Button data-action="dashboards.list.new-dashboard" variant="primary" icon={Plus} onClick={() => setOpen(true)}>New dashboard</Button>}><RecordTable resource="dashboards" canCreate={false} onOpen={(r) => router.push(`/dashboards/${r.id}`)} columns={['name', 'description', { key: 'created_by', label: 'Made by', render: (r) => <UserAvatar id={r.created_by} size={20} withName /> }, 'visibility']} empty={{ title: 'No dashboards yet', body: 'Put figures from boards, projects and money side by side.' }} />
    <Dialog data-action="dashboards.list.dashboard.new-dashboard" open={open} onOpenChange={setOpen} title="New dashboard" size="lg" footer={<><Button data-action="dashboards.list.cancel" onClick={() => setOpen(false)}>Cancel</Button><Button data-action="dashboards.list.create-dashboard" variant="primary" loading={make.isPending} onClick={go}>Create dashboard</Button></>}><form onSubmit={(e) => { e.preventDefault(); go() }} className="grid gap-3 sm:grid-cols-2"><FormField label="Name" error={make.error?.message}>{(p) => <Input data-action="dashboards.list.name" {...p} autoFocus value={name} placeholder={pick === 'blank' ? 'Monthly review' : start.name} onChange={(e) => setName(e.target.value)} />}</FormField><FormField label="Who can see it">{(p) => <Select data-action="dashboards.list.who-can-see-it" {...p} value={vis} onChange={(v) => v && setVis(v)} options={[{ value: 'main', label: 'Everyone in the organisation' }, { value: 'private', label: 'Only me' }]} />}</FormField></form>
      <h3 className="mt-5 mb-2 text-sm">Start from</h3><div role="radiogroup" aria-label="Starting point" className="grid gap-2 sm:grid-cols-2">{STARTERS.filter((s) => !s.needs || can(s.needs)).map((s) => <button data-action="dashboards.list.open-name" key={s.key} data-item={s.key} role="radio" aria-checked={pick === s.key} onClick={() => setPick(s.key)} className={cn('flex items-start gap-2.5 rounded-lg border p-2.5 text-left', pick === s.key ? 'border-accent bg-accent-soft' : 'border-line hover:bg-hover')}><Icon name={s.icon} className="mt-0.5 size-4 text-accent" /><span><span className="block text-sm font-medium">{s.name}</span><span className="text-xs text-ink-2">{s.description}</span></span></button>)}</div></Dialog></PageFrame>
}
