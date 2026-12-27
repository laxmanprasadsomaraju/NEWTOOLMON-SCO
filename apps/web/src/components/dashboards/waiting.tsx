/** What others changed on a page since it was shared outside, and the button that lets it show. */
import { useQuery } from '@tanstack/react-query'
import { Eye } from 'lucide-react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { useAction } from '@/lib/data'
import { Button } from '@/components/ui'

export type Changer = { id: string | null; name: string | null; agent: string | null }
type Held = { changed_by: Changer[]; parts: { id: string | null; title: string }[]; as_of: Record<string, number> }
const named = (l: Changer[]) => l.map((c) => (c.agent ? `${c.agent} for ${c.name ?? 'someone who left'}` : c.name ?? 'Someone who left')).join(', ')
export function Waiting({ link, mail, by }: { /** The public link it is about. */ link?: string; /** Or the schedule. */ mail?: string; by: Changer[] }) {
  const q = useQuery({ queryKey: ['share_links', 'waiting', link ?? mail, by], queryFn: () => (mail ? api.get<Held>(`/dashboard-schedules/${mail}/waiting`) : api.get<Held>(`/share-links/${link}/waiting`)), staleTime: 0 }), yes = useAction(() => (mail ? api.post(`/dashboard-schedules/${mail}/confirm`, { as_of: q.data?.as_of }) : api.post(`/share-links/${link}/confirm`, { as_of: q.data?.as_of })), ['share_links', 'dashboard_schedules'], true)
  if (!q.data?.parts.length && !q.error) return null
  return <div data-region="dashboards.waiting" className="mt-2 grid gap-2 rounded-lg bg-warn-soft p-3 text-sm"><p className="font-medium">{q.data ? (q.data.parts.length === 1 ? 'One part waits for you' : `${q.data.parts.length} parts wait for you`) : 'Some parts may wait for you'}</p>
    <p className="text-ink-2">{named(by)} changed this page. People outside see a note in place of {q.data ? q.data.parts.map((p) => p.title).join(', ') : 'the changed parts'}, until you let it show. From then on they see what you may see.</p>
    {(yes.error ?? q.error) && <p role="alert" className="text-danger">{(yes.error ?? q.error)!.message}</p>}
    <div><Button data-action="dashboards.waiting.show" size="xs" icon={Eye} disabled={!q.data} loading={yes.isPending} onClick={() => yes.mutate(undefined, { onSuccess: () => { toast('People outside see it as it is now') }, onError: () => { void q.refetch() } })}>Show as it is now</Button></div></div>
}
