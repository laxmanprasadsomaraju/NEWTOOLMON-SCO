'use client'
import { Plus } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useCan } from '@/lib/data'
import { PagesList } from '@/components/pages/list'
import { Button } from '@/components/ui'
export function SavedReports() {
  const router = useRouter(), make = useCan()('work', true)
  return <PagesList kind="saved_report" title="Saved reports" crumbs={[{ label: 'Reports', href: '/reports' }]} actions={make && <Button data-action="reports.saved-list.new" variant="primary" icon={Plus} onClick={() => router.push('/reports/new')}>New report</Button>} empty={{ title: 'No saved reports yet', body: 'Reports you or your team save appear here, in folders if you like.' }} />
}
