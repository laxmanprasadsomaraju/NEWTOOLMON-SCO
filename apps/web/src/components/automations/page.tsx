'use client'
import { useRouter, useSearchParams } from 'next/navigation'
import { useMe } from '@/lib/data'
import { PageFrame, Tabs } from '@/components/ui'
import { AutomationsPanel } from './panel'
import { Webhooks } from './webhooks'
export function AutomationsPage() {
  const role = useMe().data?.role, admin = role === 'owner' || role === 'admin', sp = useSearchParams(), router = useRouter(), tab = admin && sp.get('tab') === 'webhooks' ? 'webhooks' : 'automations'
  return <PageFrame title="Automations" toolbar={admin && <Tabs data-action="automations.tabs" value={tab} onChange={(t) => router.replace(t === 'webhooks' ? '/automations?tab=webhooks' : '/automations')} tabs={[{ value: 'automations', label: 'Automations' }, { value: 'webhooks', label: 'Webhooks' }]} />}>{tab === 'webhooks' ? <Webhooks /> : <AutomationsPanel />}</PageFrame>
}
