'use client'
import { FileSignature, FileUp, ShieldCheck } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import type { Filter } from '@/lib/api'
import { useCan, useMe } from '@/lib/data'
import { KIND_NAME, OPEN } from '@/lib/agreements/status'
import { useSummary } from '@/lib/agreements/summary'
import type { Kind, Summary } from '@/lib/agreements/types'
import { Button, PageFrame, Pill, Select, StatusPill, Tabs } from '@/components/ui'
import { RecordTable } from '@/components/records'
import { Gate, Stats, useParam } from '@/components/business'
import { PaperTabs } from './hub'
import { NewAgreement } from './new-agreement'

const span = (h: number) => (h < 1 ? 'under an hour' : h < 48 ? `${Math.round(h)} h` : `${Math.round(h / 24)} days`)
/** Status as people think of it: signed ones say whether they are still running. */
export const AgreementStatus = ({ row }: { row: { status: string; lifecycle?: string | null } }) => <StatusPill status={row.status === 'completed' ? (row.lifecycle && row.lifecycle !== 'active' ? row.lifecycle : 'signed') : row.status === 'partially_signed' ? 'partially_signed' : row.status} />
function List() {
  const router = useRouter(), can = useCan(), me = useMe().data?.user.id, [view, setView] = useParam('view', 'all'), [kind, setKind] = useState<string | null>(null), [add, setAdd] = useState<'template' | 'pdf' | null>(null), s = useSummary(), n = s.data
  const eq = (field: string, value: unknown): Filter => ({ field, op: 'eq', value }), views: Record<string, Filter | undefined> = { all: undefined, mine: eq('owner_id', me), me: { field: 'id', op: 'in', value: n?.waiting_on_me.map((x) => x.agreement_id) ?? [] }, others: { field: 'status', op: 'in', value: OPEN }, drafts: { field: 'status', op: 'in', value: ['draft', 'pending_approval', 'approved'] }, signed: eq('status', 'completed'), expiring: eq('lifecycle', 'expiring') }
  const parts = [views[view], kind ? eq('kind', kind) : undefined].filter((f): f is Filter => !!f), sum = (...k: (keyof Summary['by_status'])[]) => k.reduce((a, x) => a + (n?.by_status[x] ?? 0), 0)
  return <PageFrame title="Agreements" icon={FileSignature} tabs={<PaperTabs />} actions={<><Link data-action="agreements.list-page.check-a-signed-file" href="/verify" className="flex h-8 items-center gap-1.5 rounded-md px-2 text-sm text-ink-2 hover:bg-hover hover:text-ink [&_svg]:size-4"><ShieldCheck />Check a signed file</Link>{can('agreements', true) && <Button data-action="agreements.list-page.sign-a-pdf" icon={FileUp} onClick={() => setAdd('pdf')}>Get a PDF signed</Button>}</>}>
    {!s.error && <Stats className="mb-5" loading={s.isPending} items={[{ label: 'Waiting for you', value: n?.waiting_on_me.length ?? 0, tone: n?.waiting_on_me.length ? 'warn' : undefined }, { label: 'Out for signature', value: sum('sent', 'viewed', 'partially_signed') }, { label: 'Signed', value: sum('completed') }, { label: 'Time to sign', value: n?.median_hours != null ? span(n.median_hours) : '–', note: 'Half are faster' }]} />}
    <Tabs data-action="agreements.list-page.tabs" value={view} onChange={setView} tabs={[{ value: 'all', label: 'All' }, { value: 'me', label: 'Waiting for me', count: n?.waiting_on_me.length || undefined }, { value: 'others', label: 'Waiting for others' }, { value: 'drafts', label: 'Drafts' }, { value: 'signed', label: 'Signed' }, { value: 'expiring', label: 'Ending soon', count: n?.expiring || undefined }, { value: 'mine', label: 'Mine' }]} />
    <div className="pt-4"><RecordTable resource="agreements" noun="agreement" canCreate={can('agreements', true)} onCreate={() => setAdd('template')} filter={parts.length ? { and: parts } : undefined} onOpen={(r) => router.push(`/agreements/${r.id}`)} toolbar={<Select data-action="agreements.list-page.type" aria-label="Type" className="h-7.5 w-36" clearable placeholder="Any type" value={kind} onChange={setKind} options={Object.entries(KIND_NAME).map(([value, k]) => ({ value, label: k.label }))} />}
      empty={view === 'all' ? { title: 'No agreements yet', body: 'Start from a template, a PDF or a quote. Clients read and sign from a link.' } : { title: 'Nothing here', body: 'Agreements appear here as they move along.' }}
      columns={['title', { key: 'status', render: (r) => <AgreementStatus row={r as never} /> }, { key: 'number', label: 'Number' }, { key: 'kind', label: 'Type', render: (r) => <Pill>{KIND_NAME[r.kind as Kind]?.label}</Pill> }, { key: 'company_id', label: 'Client', render: (r) => r.company_id ? <Link data-action="agreements.list-page.open-companies" className="hover:underline" href={`/companies/${r.company_id}`} onClick={(e) => e.stopPropagation()}>{r._labels?.company_id}</Link> : null }, { key: 'owner_id', label: 'Owner' }, { key: 'expires_at', label: 'Sign by' }, { key: 'end_date', label: 'Ends' }]} /></div>
    <NewAgreement open={!!add} how={add ?? undefined} onOpenChange={() => setAdd(null)} /></PageFrame>
}
export function AgreementsPage() { return <Gate module="agreements" title="Agreements"><List /></Gate> }
