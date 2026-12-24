'use client'
import { useRouter, useSearchParams } from 'next/navigation'
import { qs } from '@/lib/api'
import { useCan, useMe } from '@/lib/data'
import { PageFrame, Tabs } from '@/components/ui'
import { Alerts } from './alerts'
import { Runs } from './flow/run'
import { AutomationsPanel } from './panel'
import { Webhooks } from './webhooks'
/** One place for everything that happens by itself. Alerts are for everyone, the rest for those who may change work. */
export function AutomationsPage() {
  const role = useMe().data?.role, admin = role === 'owner' || role === 'admin', can = useCan()('work', true), sp = useSearchParams(), router = useRouter()
  const tabs = [...(can ? [{ value: 'workflows', label: 'Workflows' }] : []), { value: 'alerts', label: 'Alerts' }, ...(can ? [{ value: 'runs', label: 'Runs' }] : []), ...(admin ? [{ value: 'webhooks', label: 'Webhooks' }] : []), ...(can ? [{ value: 'templates', label: 'Templates' }] : [])], asked = sp.get('tab'), tab = tabs.find((t) => t.value === asked)?.value ?? tabs[0]!.value
  const go = (o: Record<string, string | null | undefined>) => router.replace(`/automations${qs(o)}`, { scroll: false })
  return <PageFrame title="Automate" toolbar={<Tabs data-action="automations.tabs" value={tab} onChange={(t) => go({ tab: t })} tabs={tabs} />}>
    {tab === 'alerts' ? <Alerts at={sp.get('alert')} /> : tab === 'runs' ? <Runs of={sp.get('of')} open={sp.get('run')} onOf={(of) => go({ tab, of })} onOpen={(run) => go({ tab, of: sp.get('of'), run })} /> : tab === 'webhooks' ? <Webhooks /> : <AutomationsPanel key={tab} only={tab === 'templates' ? 'recipes' : 'list'} onListed={() => go({ tab: 'workflows' })} />}</PageFrame>
}
