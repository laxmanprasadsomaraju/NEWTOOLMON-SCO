'use client'
import { useQuery } from '@tanstack/react-query'
import { api, type Page } from '@/lib/api'
import { ErrorState, Skeleton } from '@/components/ui'
import { RecordTable } from '@/components/records'
import { Panel } from '../settings/parts'
type Service = { name: string; host: string; gets: string; where: string }
export function Register() {
  const q = useQuery({ queryKey: ['privacy-services'], queryFn: () => api.get<Page<Service> & { mail_ready: boolean }>('/privacy/services') })
  return <><Panel title="Processing register" body="What personal data you use, for what and for how long. It starts with what this product does. Correct it and add what you do elsewhere, and fill in the legal basis." actions={<a data-action="privacy.register.download-as-csv" href="/api/v1/privacy/register.csv" download className="inline-flex h-8.5 items-center rounded-md border border-line-strong px-3 text-sm font-medium hover:bg-hover">Download as CSV</a>}><RecordTable resource="processing_activities" noun="activity" sort="name" columns={['name', 'purpose', 'people', 'keep_for', 'legal_basis']} empty={{ title: 'The register is empty' }} /></Panel>
    <Panel title="Outside services in use" body="Everything this organisation has switched on that sends data out of this server.">{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !q.data ? <Skeleton className="h-24" /> : <>{!q.data.mail_ready && <p role="status" className="mb-3 rounded-md bg-warn-soft px-3 py-2.5 text-sm">Email is not set up on this server, so codes and answers to privacy requests don’t reach anyone yet.</p>}{!q.data.data.length ? <p className="text-sm text-ink-2">None.</p> : <ul className="divide-y divide-line border-y border-line text-sm">{q.data.data.map((s, i) => <li key={i} className="py-2.5"><p><span className="font-medium">{s.name}</span> <span className="break-all text-ink-2">{s.host}</span></p><p className="text-ink-2">Gets: {s.gets}</p><p className="text-xs text-ink-3">Change it in: {s.where}</p></li>)}</ul>}</>}</Panel></>
}
