'use client'
import { ProjectStatusCell } from '@/components/projects/status'
import { useQuery } from '@tanstack/react-query'
import { Building2, ExternalLink, Trash2 } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useEffect, useState } from 'react'
import { startOfMonth, subMonths } from 'date-fns'
import { api, type Filter, type Row } from '@/lib/api'
import { useCan, useList, useMe, useRemove, useRow, useSave } from '@/lib/data'
import { compactMoney, date, human, iso } from '@/lib/format'
import { baseValue, probability } from '@/lib/pipeline'
import { Button, Confirm, ErrorState, FormField, IconButton, Input, PageFrame, Pill, TabPanel, Tabs } from '@/components/ui'
import { RecordTable } from '@/components/records'
import { UpdatesThread } from '@/components/updates'
import { Chart } from '@/components/charts'
import { Everything } from '@/components/agreements/everything'
import { type Agg, Connections, EventFeed, FilesPanel, Rows, Section, Stats, useAgg, useBase, useFinance, useFollow, useParam } from '@/components/business'
import { RecordLookups } from '@/components/custom-fields'
import { InlineFields } from '@/components/inline-fields'
import { ClientOrders } from '@/components/finance/client-orders'
import { DocumentsPanel } from '@/components/finance/documents-panel'
import { BankDetails } from '@/components/finance/bank-details'
import { ClientStatement } from '@/components/finance/client-statement'
import { Emails } from '../mail/emails'
import { Activities } from './activities'
import { COMPANY_KIND } from './companies-page'
import { CONTACT_FIELDS } from './contacts-page'
import { ContactDrawer } from './contact-drawer'
import { usePipelines } from './use-pipeline'
import { PortalPeople } from '@/components/portal/team'
import { Score } from './scores'

const ISSUED: Filter = { field: 'status', op: 'not_in', value: ['draft', 'pending_approval', 'approved', 'void', 'declined'] }
const ADDRESS = [['street', 'Street'], ['city', 'City'], ['region', 'State or region'], ['postal_code', 'Postal code'], ['country', 'Country']] as const
function Address({ company, can }: { company: Row; can: boolean }) {
  const save = useSave('companies'); const [a, setA] = useState<Record<string, string>>(company.address ?? {}); useEffect(() => setA(company.address ?? {}), [JSON.stringify(company.address)]) // eslint-disable-line react-hooks/exhaustive-deps
  return <Section title="Address"><div className="grid gap-x-4 gap-y-3 sm:grid-cols-2" onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget) && JSON.stringify(a) !== JSON.stringify(company.address ?? {})) save.mutate({ id: company.id, address: a }) }}>{ADDRESS.map(([k, l]) => <FormField key={k} data-item={k} label={l} className={k === 'street' ? 'sm:col-span-2' : ''}>{(p) => <Input data-action="crm.company-page.set-a" {...p} readOnly={!can} autoComplete="off" value={a[k] ?? ''} onChange={(e) => setA({ ...a, [k]: e.target.value })} />}</FormField>)}</div></Section>
}
function Numbers({ id }: { id: string }) {
  const base = useBase(), fin = useFinance(); const { stages } = usePipelines(); const mine: Filter = { and: [{ field: 'company_id', op: 'eq', value: id }, ISSUED] }; const from = iso(startOfMonth(subMonths(new Date(), 11)))
  const billed = useAgg('documents', 'subtotal_base', 'kind', mine, fin.see), due = useAgg('documents', 'balance_base', 'kind', mine, fin.see), late = useAgg('documents', 'balance_base', 'status', mine, fin.see); const deals = useList('deals', { filter: { field: 'company_id', op: 'eq', value: id }, limit: 1000 })
  const months = useQuery({ queryKey: ['documents', 'agg', 'months', id], enabled: fin.see, queryFn: () => api.post<Agg>('/query', { source: 'documents', measure: { agg: 'sum', field: 'subtotal_base' }, group_by: [{ field: 'issue_date', bucket: 'month' }], filter: { and: [mine, { field: 'kind', op: 'in', value: ['invoice', 'prepayment_invoice', 'credit_note'] }, { field: 'issue_date', op: 'gte', value: from }] }, limit: 1000 }) })
  const pick = (q: typeof billed, ...k: string[]) => (q.data ?? []).filter(([g]) => k.includes(g)).reduce((s, [, v]) => s + v, 0); const sales = ['invoice', 'prepayment_invoice', 'credit_note']
  const open = (deals.data?.data ?? []).filter((d) => stages.find((s) => s.id === d.stage_id)?.kind === 'open'); const m = (v: number) => compactMoney(v, base); const overdue = pick(late, 'overdue')
  const by = new Map((months.data?.rows ?? []).map((r): [string, number] => { const c = months.data!.columns; return Array.isArray(r) ? [String(r[0]).slice(0, 7), Number(r.at(-1))] : [String(r[c[0]!.key]).slice(0, 7), Number(r[c.at(-1)!.key])] })); const series = Array.from({ length: 12 }, (_, i) => { const d = startOfMonth(subMonths(new Date(), 11 - i)); return { month: date(d, 'MMM yy'), value: by.get(iso(d).slice(0, 7)) ?? 0 } })
  const spent = pick(billed, 'bill')
  return <div className="grid gap-4"><Stats loading={(fin.see && billed.isPending) || deals.isPending} items={[fin.see && { label: 'Invoiced, excl. tax', value: m(pick(billed, ...sales)), note: 'All time' }, fin.see && { label: 'Outstanding', value: m(pick(due, ...sales)) }, fin.see && overdue > 0 && { label: 'Overdue', value: m(overdue), tone: 'danger' }, { label: 'Open deals', value: m(open.reduce((s, d) => s + baseValue(d), 0)), note: `${open.length} ${open.length === 1 ? 'deal' : 'deals'} · ${m(open.reduce((s, d) => s + (baseValue(d) * probability(d, stages.find((x) => x.id === d.stage_id))) / 100, 0))} weighted` }, fin.see && spent !== 0 && { label: 'Bought from them', value: m(spent) }]} />
    {fin.see && series.some((r) => r.value) && <div className="card p-4"><h2 className="mb-2 text-sm">Invoiced per month, excl. tax</h2><Chart title="Invoiced per month" type="bar" format="money" height={180} x="month" rows={series} series={[{ key: 'value', label: 'Invoiced' }]} /></div>}</div>
}
export function CompanyPage({ id }: { id: string }) {
  const q = useRow('companies', id); const c = q.data; useFollow(id, c, (to) => router.replace(`/companies/${to}`)); const me = useMe().data; const can = useCan(); const edit = can('crm', true); const fin = useFinance(); const router = useRouter(); const [tab, setTab] = useParam('tab', 'overview'); const [contact, setContact] = useParam('contact'); const del = useRemove('companies'); const [ask, setAsk] = useState(false)
  if (q.error) return <PageFrame title="Company" crumbs={[{ label: 'Companies', href: '/companies' }]}><ErrorState error={q.error} retry={() => q.refetch()} /></PageFrame>
  if (!c) return <PageFrame title=" "><Rows /></PageFrame>
  const mine: Filter = { field: 'company_id', op: 'eq', value: id }; const site = c.website ? (/^https?:\/\//.test(c.website) ? c.website : `https://${c.website}`) : null; const supplier = c.kind === 'supplier'
  return <PageFrame title={c.name} icon={Building2} crumbs={[{ label: 'Companies', href: '/companies' }]} actions={<><Pill color={COMPANY_KIND[c.kind]}>{human(c.kind)}</Pill><Score kind="companies" row={c} />{site && <a data-action="crm.company-page.website" href={site} target="_blank" rel="noreferrer" className="flex items-center gap-1 text-sm link">Website<ExternalLink className="size-3.5" /></a>}{can('crm', 'delete') && <IconButton data-action="crm.company-page.delete-company" label="Delete company" icon={Trash2} onClick={() => setAsk(true)} />}</>}>
    <Tabs data-action="crm.company-page.tabs" value={tab} onChange={setTab} tabs={[{ value: 'overview', label: 'Overview' }, { value: 'everything', label: 'Everything' }, { value: 'contacts', label: 'Contacts' }, { value: 'deals', label: 'Deals' }, ...(can('projects') ? [{ value: 'projects', label: 'Projects' }] : []), ...(fin.see ? [{ value: 'documents', label: 'Documents' }, ...(supplier ? [] : [{ value: 'statement', label: 'Statement' }]), { value: 'retainers', label: 'Retainers' }] : []), { value: 'activities', label: 'Activities' }, { value: 'emails', label: 'Emails' }, { value: 'thread', label: 'Discussion' }, { value: 'files', label: 'Files' }, { value: 'portal', label: 'Client logins' }, { value: 'links', label: 'Connections' }]}><div className="pt-5">
      <TabPanel value="overview"><div className="grid gap-6 xl:grid-cols-[minmax(0,1fr)_340px]"><div className="grid content-start gap-6"><Numbers id={id} /><Section title="Details"><InlineFields resource="companies" row={c} fields={['name', ['kind', 'Type'], 'email', 'phone', 'website', 'industry', 'size', 'currency', ['payment_terms_days', 'Payment terms, days'], 'credit_limit', ['rate_discount_pct', 'Off hourly prices, %'], ['vat_number', 'VAT number'], ['reg_number', 'Registration number'], ['e_invoice', 'Gets electronic invoices'], ['buyer_reference', 'Reference they want on invoices'], ['e_address', 'Electronic address'], ['owner_id', 'Owner'], ['parent_id', 'Parent company'], 'tags', 'notes']} /><RecordLookups resource="companies" row={c} /></Section><Address company={c} can={edit} />{fin.edit && <Section title="Bank details"><BankDetails whose={{ kind: 'companies', id }} /></Section>}</div><Section title="History" className="content-start"><EventFeed type="company" id={id} /></Section></div></TabPanel>
      <TabPanel value="everything"><Everything type="company" id={id} start={{ company_id: id, _labels: { company_id: c.name } }} /></TabPanel>
      <TabPanel value="contacts"><RecordTable resource="contacts" filter={mine} defaults={{ company_id: id }} formFields={CONTACT_FIELDS} columns={['name', { key: 'position', label: 'Job title' }, 'email', 'phone']} onOpen={(r) => setContact(r.id)} empty={{ title: 'No contacts yet', body: `Add the people you talk to at ${c.name}.` }} /></TabPanel>
      <TabPanel value="deals"><RecordTable resource="deals" filter={mine} defaults={{ company_id: id }} formFields={['name', 'value', 'currency', 'contact_id', 'expected_close', 'owner_id', 'source']} columns={['name', { key: 'stage_id', label: 'Stage' }, 'value', 'expected_close', { key: 'owner_id', label: 'Owner' }]} onOpen={(r) => router.push(`/deals?deal=${r.id}`)} /></TabPanel>
      <TabPanel value="projects"><RecordTable resource="projects" filter={mine} defaults={{ company_id: id, currency: c.currency }} formFields={['name', 'billing', 'manager_id', 'start_date', 'due_date', 'budget_hours', 'budget_amount']} columns={['name', { key: 'status', render: (r) => <ProjectStatusCell row={r} /> }, { key: 'health', edit: true }, 'start_date', { key: 'due_date', edit: true }, { key: 'manager_id', label: 'Manager', edit: true }]} onOpen={(r) => router.push(`/projects/${r.id}`)} /></TabPanel>
      {fin.see && <TabPanel value="documents"><DocumentsPanel filter={mine} create={supplier ? ['purchase_order', 'bill'] : ['quote', 'invoice', 'contract']} defaults={{ company_id: id, currency: c.currency, _labels: { company_id: c.name } }} />{!supplier && <div className="mt-6"><ClientOrders company={{ id }} title /></div>}</TabPanel>}
      {fin.see && <TabPanel value="statement"><ClientStatement company={id} /></TabPanel>}
      {fin.see && <TabPanel value="retainers"><RecordTable resource="retainers" filter={mine} defaults={{ company_id: id, currency: c.currency, period: 'month', start_date: iso(startOfMonth(new Date())), active: true }} columns={['name', 'period', 'hours', 'amount', 'active']} onOpen={(r) => router.push(`/retainers?retainer=${r.id}`)} /></TabPanel>}
      <TabPanel value="emails"><Emails about={{ company_id: id }} /></TabPanel><TabPanel value="activities"><Activities filter={mine} defaults={{ company_id: id }} /></TabPanel><TabPanel value="thread"><UpdatesThread objectType="company" objectId={id} /></TabPanel><TabPanel value="files"><FilesPanel type="company" id={id} canWrite={edit} /></TabPanel><TabPanel value="portal"><div className="max-w-3xl"><PortalPeople company={id} name={c.name} canEdit={['owner', 'admin', 'manager'].includes(me?.role ?? '')} /></div></TabPanel><TabPanel value="links"><Connections type="company" id={id} /></TabPanel></div></Tabs>
    <ContactDrawer id={contact} onClose={() => setContact(null)} /><Confirm data-action="crm.company-page.delete-this-company" open={ask} onOpenChange={setAsk} title="Delete this company?" body="It moves to the trash and can be restored. Documents already issued keep its name." action="Delete company" loading={del.isPending} onConfirm={() => del.mutate(id, { onSuccess: () => router.push('/companies') })} /></PageFrame>
}
