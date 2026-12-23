'use client'
import { X } from 'lucide-react'
import { useCan, useMembers } from '@/lib/data'
import { PERIODS, type DashFilters } from '@/lib/widgets'
import { MultiSelect } from '@/components/filter-builder'
import { RefPicker } from '@/components/records'
import { Avatar, Button, Input, Select } from '@/components/ui'
export function FilterBar({ value: f, onChange, end }: { value: DashFilters; onChange: (f: DashFilters) => void; end?: React.ReactNode }) {
  const members = useMembers().data ?? [], can = useCan(), any = f.period || f.users?.length || f.project_id, set = (p: Partial<DashFilters>) => onChange({ ...f, ...p })
  return <div className="no-print flex flex-wrap items-center gap-2"><Select data-action="dashboards.filters.period" aria-label="Period" className="h-7.5 w-36" clearable placeholder="Any time" value={f.period} options={PERIODS.map(([value, label]) => ({ value, label }))} onChange={(p) => set({ period: p ?? undefined, ...(p === 'custom' ? {} : { from: undefined, to: undefined }) })} />
    {f.period === 'custom' && <><Input data-action="dashboards.filters.from" type="date" aria-label="From" className="h-7.5 w-36" value={f.from ?? ''} max={f.to} onChange={(e) => set({ from: e.target.value || undefined })} /><Input data-action="dashboards.filters.to" type="date" aria-label="To" className="h-7.5 w-36" value={f.to ?? ''} min={f.from} onChange={(e) => set({ to: e.target.value || undefined })} /></>}
    <MultiSelect data-action="dashboards.filters.people" label="People" placeholder="Anyone" className="h-7.5! w-36" value={f.users ?? []} onChange={(users) => set({ users: users.length ? users : undefined })} options={members.map((m) => ({ value: m.user_id, label: m.name, icon: <Avatar name={m.name} src={m.avatar_url} color={m.color} size={20} /> }))} />
    {can('projects') && <RefPicker data-action="dashboards.filters.project" resource="projects" aria-label="Project" className="h-7.5 w-40" placeholder="Any project" value={f.project_id} onChange={(id) => set({ project_id: id ?? undefined })} />}{any && <Button data-action="dashboards.filters.clear" variant="ghost" icon={X} onClick={() => onChange({})}>Clear</Button>}{end}</div>
}
