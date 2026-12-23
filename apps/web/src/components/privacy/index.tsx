'use client'
import { useState } from 'react'
import { TabPanel, Tabs } from '@/components/ui'
import { Breaches } from './breaches'
import { DoNotContact } from './contact-lists'
import { FindPerson } from './person'
import { Register } from './register'
import { Requests } from './requests'
import { Retention } from './retention'
const TABS = [['requests', 'Requests', Requests], ['person', 'Find a person', FindPerson], ['retention', 'Keep and delete', Retention], ['contact', 'Do not contact', DoNotContact], ['breaches', 'Breach log', Breaches], ['register', 'Register and services', Register]] as const
export function Privacy() {
  const [tab, setTab] = useState<string>('requests')
  return <Tabs data-action="privacy.tabs" value={tab} onChange={setTab} tabs={TABS.map(([value, label]) => ({ value, label }))}>{TABS.map(([k, , Page]) => <TabPanel key={k} value={k} className="pt-5 outline-none"><Page /></TabPanel>)}</Tabs>
}
