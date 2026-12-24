'use client'
import { Plus } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useCan } from '@/lib/data'
import { RecordTable } from '@/components/records'
import { Button, PageFrame, UserAvatar } from '@/components/ui'
export function DashboardList() {
  const router = useRouter(), can = useCan(), pick = () => router.push('/dashboards/gallery')
  return <PageFrame title="Dashboards" actions={<Button data-action="dashboards.list.new-dashboard" variant={can('work', true) ? 'primary' : 'secondary'} icon={can('work', true) ? Plus : undefined} onClick={pick}>{can('work', true) ? 'New dashboard' : 'Ready-made dashboards'}</Button>}><RecordTable resource="dashboards" canCreate={false} onOpen={(r) => router.push(`/dashboards/${r.id}`)} columns={['name', 'description', { key: 'created_by', label: 'Made by', render: (r) => <UserAvatar id={r.created_by} size={20} withName /> }, 'visibility']} empty={{ title: 'No dashboards yet', body: 'Start from a ready-made one for your role, or put your own figures side by side.' }} /></PageFrame>
}
