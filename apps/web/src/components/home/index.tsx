'use client'
import { Info, Lock, SlidersHorizontal, TriangleAlert } from 'lucide-react'
import type { ComponentType } from 'react'
import { useCan, useMe, type Module } from '@/lib/data'
import { cn, date } from '@/lib/format'
import { isCurrent, useContent, type Announcement } from '@/lib/cms'
import { useUserSetting, type HomeSettings } from '@/lib/user-settings'
import { Button, Empty, Menu, PageFrame } from '@/components/ui'
import { Approvals, AtRisk, Favourites, MyProjects, Notes, Overdue, ReadyToInvoice, Recent } from './lists'
import { SetupCard } from '@/components/setup'
import { ForOthers, HomeCard } from '@/components/onboarding/home'
import { AwaySoon } from '@/components/cover/mark'
import { Signatures } from './signatures'
import { TimerCard, Today, Upcoming, WeekCard } from './work'

type Block = { key: string; label: string; side?: boolean; needs?: Module; write?: boolean; lead?: boolean; view: ComponentType }
/** What a person can see depends on their role; what they do see is theirs to change. */
const BLOCKS: Block[] = [
  { key: 'new-people', label: 'For new people', view: ForOthers }, { key: 'today', label: 'Today', needs: 'work', view: Today }, { key: 'week', label: 'My week', needs: 'time', write: true, view: WeekCard }, { key: 'projects', label: 'My projects', needs: 'projects', view: MyProjects }, { key: 'signatures', label: 'Signatures', needs: 'agreements', view: Signatures }, { key: 'approvals', label: 'Approvals', view: Approvals }, { key: 'away', label: 'Away soon', needs: 'work', view: AwaySoon }, { key: 'upcoming', label: 'Coming up', needs: 'work', view: Upcoming }, { key: 'risk', label: 'Projects to watch', needs: 'projects', lead: true, view: AtRisk }, { key: 'ready', label: 'Ready to invoice', needs: 'projects', view: ReadyToInvoice }, { key: 'overdue', label: 'Overdue invoices', needs: 'finance', view: Overdue },
  { key: 'timer', label: 'Time today', side: true, needs: 'time', write: true, view: TimerCard }, { key: 'notes', label: 'Unread', side: true, view: Notes }, { key: 'favourites', label: 'Favourites', side: true, needs: 'work', view: Favourites }, { key: 'recent', label: 'Recently updated', side: true, needs: 'work', view: Recent },
]
function Announcements() {
  const q = useContent<Announcement>('announcements', { sort: '-createdAt', limit: 20 }), live = (q.data ?? []).filter((a) => isCurrent(a)); if (!live.length) return null
  return <div className="mb-6 grid gap-2">{live.map((a) => { const warn = a.tone === 'warning', I = warn ? TriangleAlert : Info; return <div key={a.id} role="note" className={cn('flex gap-2.5 rounded-lg px-3.5 py-2.5 text-sm', warn ? 'bg-warn-soft text-warn' : a.tone === 'success' ? 'bg-ok-soft text-ok' : 'bg-info-soft text-info')}><I className="mt-0.5 size-4 shrink-0" /><p><strong className="font-semibold">{a.title}</strong>{a.body && <span className="block whitespace-pre-line text-ink">{a.body}</span>}</p></div> })}</div>
}
export function Home() {
  const me = useMe().data!, can = useCan(), [home, save] = useUserSetting<HomeSettings>('home'), hidden = home.hidden ?? []; const lead = ['owner', 'admin', 'manager'].includes(me.role)
  const mine = BLOCKS.filter((b) => (!b.needs || can(b.needs, b.write)) && (!b.lead || lead)), shown = mine.filter((b) => !hidden.includes(b.key)); const h = new Date().getHours(); const hello = h < 5 ? 'Good evening' : h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening'
  const col = (side: boolean) => { const v = shown.filter((b) => !!b.side === side); return v.length ? <div className="grid min-w-0 grid-cols-1 content-start gap-6">{v.map((b) => <b.view key={b.key} />)}</div> : null }
  const main = col(false), aside = col(true)
  // Someone invited without rights yet should learn what is missing, not look at an empty page.
  const none = !me.modules.some((m) => m.read)
  return <PageFrame title={`${hello}, ${me.user.name.split(' ')[0]}`} actions={<><span className="text-sm text-ink-2">{date(new Date(), 'EEEE d MMMM')}</span><Menu align="end" trigger={<Button data-action="home.customise" icon={SlidersHorizontal} variant="ghost">Customise</Button>} items={[{ heading: 'Show on home' }, ...mine.map((b) => ({ act: 'home.option', label: b.label, checked: !hidden.includes(b.key), onSelect: () => save({ hidden: hidden.includes(b.key) ? hidden.filter((x) => x !== b.key) : [...hidden, b.key] }) }))]} /></>}>
    <div className="max-w-6xl"><Announcements />{none && <Empty icon={Lock} title="You’re in. Now you need access." body={`Nothing in ${me.org.name} is open to you yet. Ask an owner or admin to give you an access bundle under Settings, People. This page fills up as soon as they do.`} />}<HomeCard /><SetupCard /><div className={cn('grid gap-6', main && aside && 'lg:grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)] lg:gap-8')}>{main}{aside}</div>{!shown.length && <p className="text-ink-2">Everything is hidden. Choose Customise to bring sections back.</p>}</div></PageFrame>
}
