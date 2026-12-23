'use client'
import { PageFrame, ErrorState } from '@/components/ui'
import { Gate, Rows } from '@/components/business'
import { EditorPage } from './editor-page'
import { TrackingPage } from './tracking-page'
import { useFull } from './use-agreement'
function View({ id }: { id: string }) {
  const q = useFull(id), crumbs = [{ label: 'Agreements', href: '/agreements' }]
  if (q.error && !q.data) return <PageFrame title="Agreement" crumbs={crumbs}><ErrorState error={q.error} retry={() => q.refetch()} /></PageFrame>; if (!q.data) return <PageFrame title=" " crumbs={crumbs}><Rows /></PageFrame>
  return q.data.agreement.status === 'draft' && q.data.can.edit ? <EditorPage key={`${id}-${q.data.agreement.version ?? 0}`} full={q.data} /> : <TrackingPage full={q.data} />
}
export function AgreementPage({ id }: { id: string }) { return <Gate module="agreements" title="Agreement"><View id={id} /></Gate> }
