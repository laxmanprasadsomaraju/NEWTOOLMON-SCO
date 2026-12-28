'use client'
/** Onboarding where people are anyway: on Home while it lasts, and among one's own work. */
import { ChevronDown } from 'lucide-react'
import Link from 'next/link'
import { useState } from 'react'
import { cn } from '@/lib/format'
import { buttonClass } from '@/components/ui'
import { Section } from '@/components/home/section'
import { dayWords, first, plural, share, useMine, type MyStep } from './lib'
import { DueOn, KindIcon, Pic, Ring } from './bits'

const at = (s: MyStep) => `/onboarding/journeys/${s.journey_id}?step=${s.id}`
export function HomeCard() {
  const v = useMine().data, j = v?.journeys.find((x) => x.status === 'active'); if (!v || !j) return null
  const own = v.steps.filter((s) => s.journey_id === j.id && s.own && !s.check), next = own[0]
  return <section aria-label="Your first weeks" className="card mb-6 flex flex-wrap items-center gap-x-5 gap-y-3 p-4"><Ring value={share(j)} size={52} /><div className="min-w-0 flex-1 basis-64"><h2 className="text-base">{j.purpose === 'onboarding' ? 'Your first weeks' : j.purpose === 'leaving' ? 'Your last days' : 'Your next steps'}</h2><p className="text-sm text-ink-2">{dayWords(j)}, {j.steps_done} of {plural(j.steps_total, 'step')} done.{next && <> Next: <span className="text-ink">{next.title}</span></>}</p></div><Link data-action="onboarding.home.go" className={buttonClass({ variant: 'primary', size: 'md' })} href={next ? at(next) : `/onboarding/journeys/${j.id}`}>{j.steps_done ? 'Go on' : 'Begin'}</Link></section>
}
const Row = ({ s }: { s: MyStep }) => <li data-item={s.id}><Link data-action="onboarding.home.step" href={at(s)} className="flex min-h-11 items-center gap-2.5 px-3 py-1.5 text-sm hover:bg-hover">{s.own && !s.check ? <KindIcon kind={s.kind} /> : <Pic who={s.user} name={s.person} size={22} />}<span className="min-w-0 flex-1"><span className="block truncate font-medium">{s.title}</span><span className="block truncate text-xs text-ink-2">{s.check ? `${first(s.person)} asks for your yes` : s.own ? s.phase : `For ${s.person}`}</span></span><DueOn on={s.due_on} late={s.late} /></Link></li>
/** For buddies, managers, IT and others: what somebody new needs from them. */
export function ForOthers() {
  const l = (useMine().data?.steps ?? []).filter((s) => !s.own || s.check); if (!l.length) return null
  return <Section title="For new people" href="/onboarding" more="Onboarding"><ul className="card divide-y divide-line overflow-hidden">{l.slice(0, 5).map((s) => <Row key={s.id} s={s} />)}</ul></Section>
}
/** In My work, above the tasks: they are due like everything else, but live on a page of their own. */
export function InMyWork({ text = '' }: { text?: string }) {
  const [open, setOpen] = useState(true), all = (useMine().data?.steps ?? []).filter((s) => `${s.title} ${s.person}`.toLowerCase().includes(text.toLowerCase())), soon = all.filter((s) => s.late || !s.due_on || new Date(s.due_on).getTime() < Date.now() + 14 * 86400000); if (!soon.length) return null
  return <section className="mx-auto mb-5 max-w-4xl"><h2><button data-action="onboarding.work.shut" aria-expanded={open} onClick={() => setOpen(!open)} className="flex items-center gap-1.5 pb-1.5 text-base"><ChevronDown className={cn('size-4 text-ink-3 transition-transform', !open && '-rotate-90')} />Onboarding<span className="text-sm font-normal text-ink-2">{soon.length}</span></button></h2>{open && <ul className="card divide-y divide-line overflow-hidden">{soon.map((s) => <Row key={s.id} s={s} />)}</ul>}</section>
}
