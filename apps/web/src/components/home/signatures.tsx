'use client'
import { FileSignature } from 'lucide-react'
import { shortDate } from '@/lib/format'
import { useSummary } from '@/lib/agreements/summary'
import { RowLink, Rows, Section } from './section'
/** Documents that wait for this person's own signature. */
export function Signatures() {
  const q = useSummary(), rows = q.data?.waiting_on_me ?? []
  return <Section title="Waiting for your signature" href="/agreements?view=me" end={rows.length > 0 && <span className="text-xs text-ink-3">{rows.length}</span>}><Rows q={{ ...q, data: q.data && rows.slice(0, 5) }} empty="You have nothing to sign." count={2}>{(r) => <li key={r.recipient_id}><RowLink href={`/agreements/${r.agreement_id}`}><FileSignature className="size-4 shrink-0 text-ink-3" /><span className="min-w-0 flex-1 truncate font-medium">{r.title}</span><span className="shrink-0 text-xs text-ink-2">{r.expires_at ? `By ${shortDate(r.expires_at)}` : r.role === 'approver' ? 'Approve' : 'Sign'}</span></RowLink></li>}</Rows></Section>
}
