'use client'
import { Contact, MailPlus } from 'lucide-react'
import { useState } from 'react'
import { Button, PageFrame } from '@/components/ui'
import { RecordTable } from '@/components/records'
import { useParam } from '@/components/business'
import { DuplicatesLink } from '@/components/duplicates/similar'
import { OwnerFilter } from './deals-page'
import { FromMailbox } from '../mail/contacts'
import { StartSeries } from '../mail/series'
import { ContactDrawer } from './contact-drawer'
import { useScoreColumn } from './scores'
export const CONTACT_FIELDS = ['first_name', 'last_name', 'company_id', 'position', 'email', 'phone', 'owner_id', 'birthday', 'marketing_consent', 'tags', 'notes']
export function ContactsPage() {
  const score = useScoreColumn('contacts'); const [open, setOpen] = useParam('contact'); const [owner, setOwner] = useParam('owner'); const [mail, setMail] = useState<{ ids: string[]; clear: () => void } | null>(null)
  return <PageFrame title="Contacts" icon={Contact}><RecordTable resource="contacts" chosen={(ids, clear) => <Button data-action="crm.contacts-page.series" icon={MailPlus} onClick={() => setMail({ ids, clear })}>Email series</Button>} toolbar={<><OwnerFilter value={owner} onChange={setOwner} /><DuplicatesLink resource="contacts" /><FromMailbox /></>} filter={owner ? { field: 'owner_id', op: 'eq', value: owner } : undefined} columns={['name', ...score, { key: 'company_id', label: 'Company' }, { key: 'position', label: 'Job title' }, 'email', 'phone', { key: 'owner_id', label: 'Owner' }, 'tags']} formFields={CONTACT_FIELDS} onOpen={(r) => setOpen(r.id)} empty={{ title: 'No contacts yet', body: 'People you talk to at clients, suppliers and partners.' }} />{mail && <StartSeries contacts={mail.ids.map((id) => ({ id }))} onClose={() => setMail(null)} onStarted={mail.clear} />}<ContactDrawer id={open} onClose={() => setOpen(null)} /></PageFrame>
}
