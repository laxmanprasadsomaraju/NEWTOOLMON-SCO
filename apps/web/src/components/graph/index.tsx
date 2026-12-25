'use client'
import { Waypoints } from 'lucide-react'
import { useRouter, useSearchParams } from 'next/navigation'
import { qs } from '@/lib/api'
import { Button, PageFrame } from '@/components/ui'
import { Explorer, FindRecord, type Start } from './explorer'
const read = (s: string | null): Start | null => { const m = s?.match(/^([a-z][a-z0-9_]*):([0-9a-f-]{36})$/); return m ? { type: m[1]!, id: m[2]! } : null }
/** `/graph` begins with what changed last; `?at=company:<id>` with one record; `&to=item:<id>` shows the way between two. */
export function GraphPage() {
  const sp = useSearchParams(), router = useRouter(), at = read(sp.get('at')), to = read(sp.get('to')), go = (n: { type: string; id: string }) => router.push(`/graph${qs({ at: `${n.type}:${n.id}` })}`)
  return <PageFrame title="Connections" icon={Waypoints} toolbar={<><FindRecord data-action="graph.find" className="w-72 max-w-full" placeholder="Find a client, project, person…" onPick={go} />{at && <Button data-action="graph.recent" onClick={() => router.push('/graph')}>What changed last</Button>}</>}>
    <div className="lg:h-[calc(100dvh-13rem)] lg:min-h-[26rem]"><Explorer start={at} to={to} onStart={go} /></div>
  </PageFrame>
}
