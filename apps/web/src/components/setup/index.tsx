'use client'
import { useQuery } from '@tanstack/react-query'
import { Check, X } from 'lucide-react'
import Link from 'next/link'
import { api } from '@/lib/api'
import { useCan, useMe } from '@/lib/data'
import { cn } from '@/lib/format'
import { useUserSetting, type HomeSettings } from '@/lib/user-settings'
import { ErrorState, IconButton, PageFrame, Skeleton, buttonClass } from '@/components/ui'
import { MY_STEPS, ORG_STEPS, type Step } from './steps'
type Status = { key: string; done: boolean }[]
export type Shown = Step & { done: boolean }
export function useSetup() {
  const can = useCan(), q = useQuery({ queryKey: ['setup'], queryFn: () => api.get<{ org: Status | null; mine: Status }>('/setup'), staleTime: 10_000 })
  const join = (steps: Step[], s?: Status | null): Shown[] => s ? steps.filter((x) => !x.needs || can(x.needs, true)).flatMap((x) => { const hit = s.find((y) => y.key === x.key); return hit ? [{ ...x, done: hit.done }] : [] }) : []
  // The owner's own second factor is already on the organisation's list.
  const org = join(ORG_STEPS, q.data?.org), mine = join(MY_STEPS, q.data?.mine).filter((x) => !org.some((o) => o.key === x.key)); return { ...q, org, mine }
}
const Mark = ({ done, n }: { done: boolean; n?: number }) => <span className={cn('grid size-6 shrink-0 place-items-center rounded-full text-xs font-medium', done ? 'bg-ok-soft text-ok' : 'bg-sunken text-ink-2')}>{done ? <Check className="size-3.5" strokeWidth={3} aria-label="Done" /> : n}</span>
const Bar = ({ done, of }: { done: number; of: number }) => <div role="progressbar" aria-label="Set up so far" aria-valuemin={0} aria-valuemax={of} aria-valuenow={done} className="h-1.5 overflow-hidden rounded-full bg-sunken"><div className="h-full rounded-full bg-ok" style={{ width: `${of ? (done / of) * 100 : 0}%` }} /></div>
export function SetupPage() {
  const s = useSetup(), all = [...s.org, ...s.mine], groups = [...new Set(all.map((x) => x.group))], must = all.filter((x) => !x.optional), left = must.filter((x) => !x.done).length
  if (s.error) return <PageFrame title="Set up"><ErrorState error={s.error} retry={() => s.refetch()} /></PageFrame>; if (!s.data) return <PageFrame title="Set up"><Skeleton className="h-96" /></PageFrame>
  return <PageFrame title="Set up"><div className="grid max-w-3xl gap-8"><div className="grid gap-2"><p className="text-ink-2">{left ? `${left} ${left === 1 ? 'step' : 'steps'} left. Steps tick themselves off once the thing exists, so do them in any order.` : 'The essentials are done. The rest is there when you want it.'}</p><Bar done={must.length - left} of={must.length} /></div>
    {groups.map((g) => <section key={g} aria-label={g}><h2 className="mb-1 text-lg">{g}</h2><ol className="divide-y divide-line border-y border-line">{all.filter((x) => x.group === g).map((x, i) => <li key={x.key} data-item={x.key} className="flex flex-wrap items-center gap-x-3 gap-y-2 py-3"><Mark done={x.done} n={i + 1} /><div className="min-w-[min(100%,15rem)] flex-1"><h3 className={cn('text-sm', x.done && 'text-ink-2')}>{x.title}{x.optional && !x.done && <span className="ml-2 text-xs font-normal text-ink-3">When you need it</span>}</h3><p className="text-sm text-ink-2">{x.body}</p></div><Link data-action="setup.open-step" href={x.href} className={buttonClass({ variant: x.done ? 'ghost' : 'secondary', size: 'sm' })}>{x.done ? 'Change' : x.action}</Link></li>)}</ol></section>)}
    <p className="text-sm text-ink-2">Looking for how something works? <Link data-action="setup.help" href="/help" className="text-accent-ink underline">Open the help centre</Link>, or choose the question mark at the top of any page.</p></div></PageFrame>
}
/** The next three steps, on Home until they are done or put away. */
export function SetupCard() {
  const [home, save] = useUserSetting<HomeSettings>('home'), me = useMe().data, s = useSetup(), all = [...s.org, ...s.mine], must = all.filter((x) => !x.optional), left = must.filter((x) => !x.done)
  if (home.setup?.dismissed || !s.data || !left.length) return null
  return <section aria-label="Set up" className="card mb-6"><header className="flex items-center gap-3 border-b border-line py-1.5 pr-2 pl-4"><h2 className="text-sm">{s.org.some((x) => !x.done && !x.optional) ? `Set up ${me?.org.name}` : 'Your first steps'}</h2><span className="text-xs text-ink-3 tabular-nums">{must.length - left.length} of {must.length} done</span><Link data-action="home.setup.all" href="/setup" className="ml-auto text-sm text-accent-ink hover:underline">See all steps</Link><IconButton data-action="home.setup.hide-setup" label="Hide setup" icon={X} onClick={() => save({ setup: { ...home.setup, dismissed: true } })} /></header>
    <ol className="grid divide-line max-md:divide-y md:grid-cols-3 md:divide-x">{left.slice(0, 3).map((x) => <li key={x.key} data-item={x.key} className="flex flex-col items-start gap-1 p-4"><h3 className="text-sm">{x.title}</h3><p className="flex-1 text-sm text-ink-2">{x.body}</p><Link data-action="home.setup.open-step" href={x.href} className={cn(buttonClass({ size: 'sm' }), 'mt-2')}>{x.action}</Link></li>)}</ol></section>
}
