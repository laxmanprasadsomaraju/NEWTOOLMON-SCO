'use client'
import { Plus } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useCan } from '@/lib/data'
import { PagesList } from '@/components/pages/list'
import { Button } from '@/components/ui'
export function DashboardList() {
  const router = useRouter(), make = useCan()('work', true)
  return <PagesList kind="dashboard" title="Dashboards" actions={<Button data-action="dashboards.list.new-dashboard" variant={make ? 'primary' : 'secondary'} icon={make ? Plus : undefined} onClick={() => router.push('/dashboards/gallery')}>{make ? 'New dashboard' : 'Ready-made dashboards'}</Button>} empty={{ title: 'No dashboards yet', body: 'Start from a ready-made one for your role, or put your own figures side by side.' }} />
}
