'use client'
/** Bringing people on board: who is under way, the plans they follow, what they ask, and how it goes. */
import { Plus, UserRoundPlus } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useEffect, useState } from 'react'
import { useMe } from '@/lib/data'
import { useParam } from '@/components/business'
import { Button, Empty, PageFrame } from '@/components/ui'
import { AreaTabs } from './bits'
import { InMyWork } from './home'
import { useJourneys, useMine, useRights, type Purpose } from './lib'
import { People } from './people'
import { NewPlan, Plans } from './plans'
import { Questions, useQuestions } from './questions-asked'
import { Reports } from './reports'
import { Start } from './start'

export function OnboardingPage() {
  const rights = useRights(), me = useMe().data!.user.id, router = useRouter(), [tab] = useParam('tab', 'people'), [ask, setAsk] = useParam('start'), [mail, setMail] = useParam('invited'), [why] = useParam('why'), [fresh, setFresh] = useParam('new'), [start, setStart] = useState(false), all = useJourneys({ status: 'open' }), mine = useMine().data, asked = useQuestions().data?.asked.filter((a) => !a.answers.length && !a.resolved).length
  // Somebody new only has their own way: no list around it.
  const alone = !rights.read && !!mine && !mine.following && mine.journeys.length === 1 && mine.steps.every((s) => s.own) && !!all.data?.every((j) => j.user?.id === me); useEffect(() => { if (alone) router.replace(`/onboarding/journeys/${mine!.journeys[0]!.id}`) }, [alone]) // eslint-disable-line react-hooks/exhaustive-deps
  const tabs = [{ key: 'people', label: 'People' }, ...(rights.read ? [{ key: 'plans', label: 'Plans' }] : []), ...(rights.read || mine?.following ? [{ key: 'questions', label: 'Questions', count: asked }] : []), ...(rights.reports ? [{ key: 'reports', label: 'Reports' }] : [])], at = tabs.some((t) => t.key === tab) ? tab : 'people'
  const nothing = !rights.read && all.data?.length === 0 && mine && !mine.steps.length && !mine.journeys.length
  return <PageFrame title="Onboarding" icon={UserRoundPlus} tabs={tabs.length > 1 ? <AreaTabs at={at} tabs={tabs} /> : undefined} actions={rights.write && (at === 'plans' ? <Button data-action="onboarding.new-plan" variant="primary" icon={Plus} onClick={() => setFresh('plan')}>Make a plan</Button> : <Button data-action="onboarding.start-somebody" variant="primary" icon={Plus} onClick={() => setStart(true)}>Start somebody</Button>)}>
    {at === 'plans' ? <Plans onNew={() => setFresh('plan')} /> : at === 'questions' ? <Questions /> : at === 'reports' ? <Reports /> : nothing ? <Empty icon={UserRoundPlus} title="Nothing for you here" body="If somebody new starts with you as their buddy or manager, they appear here." /> : <><InMyWork />{mine && mine.journeys.length > 0 && !rights.read && <p className="mb-4 text-sm">{mine.journeys.map((j) => <Link key={j.id} data-item={j.id} data-action="onboarding.mine" className="link" href={`/onboarding/journeys/${j.id}`}>Your own steps</Link>)}</p>}{(rights.read || !!mine?.following || !!all.data?.length) && <People onStart={() => setStart(true)} />}</>}
    {(start || ask || mail) && rights.write && <Start users={ask ? ask.split(',') : []} emails={mail ? mail.split(',') : []} purpose={(why as Purpose) || undefined} onClose={() => { setStart(false); if (ask) setAsk(null); else if (mail) setMail(null) }} />}
    {fresh === 'plan' && rights.write && <NewPlan onClose={() => setFresh(null)} />}</PageFrame>
}
