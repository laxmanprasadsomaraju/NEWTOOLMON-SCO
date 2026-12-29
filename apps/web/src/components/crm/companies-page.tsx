'use client'
import { Building2 } from 'lucide-react'
import { useRouter } from 'next/navigation'
import type { Filter } from '@/lib/api'
import { human } from '@/lib/format'
import { Pill, PageFrame, Select } from '@/components/ui'
import { RecordTable } from '@/components/records'
import { useParam } from '@/components/business'
import { DuplicatesLink } from '@/components/duplicates/similar'
import { OwnerFilter } from './deals-page'
import { useScoreColumn } from './scores'
export const COMPANY_KIND: Record<string, string> = { client: '#0f6b56', supplier: '#c2571a', partner: '#8a4fd0', lead: '#2f7de1', internal: '#6f7872' }
export const COMPANY_FIELDS = ['name', 'kind', 'email', 'phone', 'website', 'industry', 'size', 'currency', 'payment_terms_days', 'vat_number', 'reg_number', 'owner_id', 'parent_id', 'credit_limit', 'tags', 'notes']
export function CompaniesPage() {
  const router = useRouter(), score = useScoreColumn('companies'); const [kind, setKind] = useParam('kind'); const [owner, setOwner] = useParam('owner'); const and: Filter[] = []; if (kind) and.push({ field: 'kind', op: 'eq', value: kind }); if (owner) and.push({ field: 'owner_id', op: 'eq', value: owner })
  return <PageFrame title="Companies" icon={Building2}><RecordTable resource="companies" filter={and.length ? { and } : undefined} toolbar={<><Select data-action="crm.companies-page.type" aria-label="Type" className="h-7.5 w-32" placeholder="Any type" clearable value={kind || null} onChange={setKind} options={Object.entries(COMPANY_KIND).map(([value, color]) => ({ value, color, label: human(value) }))} /><OwnerFilter value={owner} onChange={setOwner} /><DuplicatesLink resource="companies" /></>} columns={['name', { key: 'kind', label: 'Type', render: (r) => <Pill color={COMPANY_KIND[r.kind]}>{human(r.kind ?? '')}</Pill> }, ...score, 'industry', 'email', 'phone', { key: 'owner_id', label: 'Owner' }, 'tags']} formFields={COMPANY_FIELDS} defaults={{ kind: kind || 'client' }} onOpen={(r) => router.push(`/companies/${r.id}`)} empty={{ title: 'No companies yet', body: 'Clients, suppliers and partners live here with everything you do together.' }} /></PageFrame>
}
