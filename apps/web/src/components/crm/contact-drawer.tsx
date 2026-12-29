'use client'
import { Mail, MailPlus, Phone, Trash2, X } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useState } from 'react'
import { useCan, useRemove, useRow } from '@/lib/data'
import { Avatar, Button, Confirm, Drawer, ErrorState, IconButton, TabPanel, Tabs } from '@/components/ui'
import { RecordTable } from '@/components/records'
import { UpdatesThread } from '@/components/updates'
import { Connections, FilesPanel, Rows, useFollow, useParam } from '@/components/business'
import { RecordLookups } from '@/components/custom-fields'
import { InlineFields } from '@/components/inline-fields'
import { useRouter } from 'next/navigation'
import { Emails } from '../mail/emails'
import { SeriesRuns, StartSeries } from '../mail/series'
import { Activities } from './activities'
import { Score } from './scores'
export function ContactDrawer({ id, onClose }: { id: string; onClose: () => void }) {
  const q = useRow('contacts', id || null); const c = q.data; const [, follow] = useParam('contact'); useFollow(id, c, follow); const may = useCan(), can = may('crm', true); const del = useRemove('contacts'); const [tab, setTab] = useState('activities'); const [ask, setAsk] = useState(false), [mail, setMail] = useState(false); const router = useRouter()
  useEffect(() => setTab('activities'), [id])
  return <Drawer data-action="crm.contact-drawer.contact" open={!!id} onOpenChange={(v) => !v && onClose()} title={c?.name ?? 'Contact'}>
    <header className="flex items-center gap-2 border-b border-line px-5 py-3">{c && <Avatar name={c.name} size={36} />}<div className="min-w-0 flex-1"><p className="truncate text-lg font-semibold">{c?.name ?? ' '}</p>{c && <p className="truncate text-sm text-ink-2">{c.position}{c.position && c.company_id && ' at '}{c.company_id && <Link data-action="crm.contact-drawer.open-companies" href={`/companies/${c.company_id}`} className="link">{c._labels?.company_id}</Link>}</p>}</div>{c && <Score kind="contacts" row={c} />}{c?.email && <IconButton data-action="crm.contact-drawer.email" label={`Email ${c.name}`} icon={Mail} onClick={() => window.location.assign(`mailto:${c.email}`)} />}{c?.phone && <IconButton data-action="crm.contact-drawer.call" label={`Call ${c.phone}`} icon={Phone} onClick={() => window.location.assign(`tel:${c.phone}`)} />}{may('crm', 'delete') && c && <IconButton data-action="crm.contact-drawer.delete-contact" label="Delete contact" icon={Trash2} onClick={() => setAsk(true)} />}<IconButton data-action="crm.contact-drawer.close" label="Close" icon={X} onClick={onClose} /></header>
    <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !c ? <Rows /> : <div className="grid grid-cols-1 gap-5"><InlineFields resource="contacts" row={c} fields={['first_name', 'last_name', 'email', 'phone', ['position', 'Job title'], ['company_id', 'Company'], ['owner_id', 'Owner'], 'birthday', ['marketing_consent', 'Marketing'], 'tags', 'notes']} /><RecordLookups resource="contacts" row={c} />
      <Tabs data-action="crm.contact-drawer.tabs" value={tab} onChange={setTab} tabs={[{ value: 'activities', label: 'Activities' }, { value: 'emails', label: 'Emails' }, { value: 'deals', label: 'Deals' }, { value: 'thread', label: 'Discussion' }, { value: 'files', label: 'Files' }, { value: 'links', label: 'Connections' }]}><div className="pt-4"><TabPanel value="emails"><div className="mb-4 grid grid-cols-1 gap-3 empty:hidden"><SeriesRuns contact={c.id} quiet /></div>{can && c.email && <Button data-action="crm.contact-drawer.series" size="sm" className="mb-3" icon={MailPlus} onClick={() => setMail(true)}>Start an email series</Button>}{mail && <StartSeries contacts={[{ id: c.id, name: c.name }]} onClose={() => setMail(false)} />}<Emails about={{ contact_id: c.id }} to={c.email} /></TabPanel><TabPanel value="activities"><Activities filter={{ field: 'contact_id', op: 'eq', value: c.id }} defaults={{ contact_id: c.id, company_id: c.company_id }} /></TabPanel><TabPanel value="deals"><RecordTable resource="deals" filter={{ field: 'contact_id', op: 'eq', value: c.id }} canCreate={false} onOpen={(r) => router.push(`/deals?deal=${r.id}`)} columns={['name', { key: 'stage_id', label: 'Stage' }, 'value', 'expected_close']} /></TabPanel><TabPanel value="thread"><UpdatesThread objectType="contact" objectId={c.id} /></TabPanel><TabPanel value="files"><FilesPanel type="contact" id={c.id} canWrite={can} /></TabPanel><TabPanel value="links"><Connections type="contact" id={c.id} /></TabPanel></div></Tabs></div>}</div>
    <Confirm data-action="crm.contact-drawer.delete-this-contact" open={ask} onOpenChange={setAsk} title="Delete this contact?" body="It moves to the trash and can be restored." action="Delete contact" loading={del.isPending} onConfirm={() => del.mutate(id, { onSuccess: () => { setAsk(false); onClose() } })} /></Drawer>
}
