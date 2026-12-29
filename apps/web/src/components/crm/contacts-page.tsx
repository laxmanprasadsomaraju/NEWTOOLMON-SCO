'use client'
import { Contact } from 'lucide-react'
import { PageFrame } from '@/components/ui'
import { RecordTable } from '@/components/records'
import { useParam } from '@/components/business'
import { DuplicatesLink } from '@/components/duplicates/similar'
import { OwnerFilter } from './deals-page'
import { FromMailbox } from '../mail/contacts'
import { ContactDrawer } from './contact-drawer'
export const CONTACT_FIELDS = ['first_name', 'last_name', 'company_id', 'position', 'email', 'phone', 'owner_id', 'birthday', 'marketing_consent', 'tags', 'notes']
export function ContactsPage() {
  const [open, setOpen] = useParam('contact'); const [owner, setOwner] = useParam('owner')
  return <PageFrame title="Contacts" icon={Contact}><RecordTable resource="contacts" toolbar={<><OwnerFilter value={owner} onChange={setOwner} /><DuplicatesLink resource="contacts" /><FromMailbox /></>} filter={owner ? { field: 'owner_id', op: 'eq', value: owner } : undefined} columns={['name', { key: 'company_id', label: 'Company' }, { key: 'position', label: 'Job title' }, 'email', 'phone', { key: 'owner_id', label: 'Owner' }, 'tags']} formFields={CONTACT_FIELDS} onOpen={(r) => setOpen(r.id)} empty={{ title: 'No contacts yet', body: 'People you talk to at clients, suppliers and partners.' }} /><ContactDrawer id={open} onClose={() => setOpen(null)} /></PageFrame>
}
