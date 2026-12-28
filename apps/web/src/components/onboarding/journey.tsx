'use client'
/** Somebody's first weeks on one page: what comes next is open, everything else is in order around it. */
import { ChevronDown, Mail, MoreHorizontal, PartyPopper, Phone, Plus } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useEffect, useMemo, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'
import { api, ApiError } from '@/lib/api'
import { useMe, useMembers } from '@/lib/data'
import { cn, date, shortDate } from '@/lib/format'
import { statusOf } from '@/lib/presence'
import { EventFeed, Rows, useParam } from '@/components/business'
import { RefPicker } from '@/components/records'
import { Button, Dialog, Empty, ErrorState, FormField, Input, Menu, PageFrame, Pill, Select, Textarea } from '@/components/ui'
import { dayWords, first, plural, PURPOSE, share, STATE, time, TOUCHES, useJourney, useRights, type Face, type FullJourney, type View } from './lib'
import { Bar, DueOn, Faces, KindIcon, Mark, Pic, Ring } from './bits'
import { StepBody, Why, type Sent } from './step'

export function JourneyPage({ id }: { id: string }) {
  const q = useJourney(id), rights = useRights(), me = useMe().data!.user.id
  if (q.error) return <PageFrame title="Onboarding">{q.error instanceof ApiError && q.error.status === 404 ? <Empty title="This isn’t there" body="It was deleted, or it isn’t shared with you." /> : <ErrorState error={q.error} retry={() => q.refetch()} />}</PageFrame>
  if (!q.data) return <PageFrame title="Onboarding"><div className="max-w-3xl"><Rows n={7} /></div></PageFrame>
  return <Body key={id} j={q.data} mine={q.data.user?.id === me} back={rights.read || q.data.me.buddy || q.data.me.manager} />
}
/** The step somebody should look at first: their own, in order; for a helper, theirs. */
export const nextOf = (l: View[]) => l.find((s) => s.can.approve) ?? l.find((s) => s.mine && s.status === 'open' && s.required && !s.first) ?? l.find((s) => s.mine && s.status === 'open' && !s.first)

function Body({ j, mine, back }: { j: FullJourney; mine: boolean; back: boolean }) {
  const qc = useQueryClient(), key = ['onboarding', 'journey', j.id], next = nextOf(j.steps), [at, setAt] = useParam('step'), [shown, setShown] = useState<string | null>(at || (mine || !j.me.whole ? next?.id : null) || null), [flip, setFlip] = useState<Record<string, boolean>>({}), live = ['waiting', 'active', 'paused'].includes(j.status), today = j.day
  useEffect(() => { if (!at) return; setShown(at); const t = setTimeout(() => document.getElementById(`step-${at}`)?.scrollIntoView({ block: 'center' }), 50); return () => clearTimeout(t) }, [at])
  const send: Sent = async (path, body, method = 'post') => { const v = await (method === 'patch' ? api.patch<View>(`/onboarding/steps/${path}`, body) : api.post<View>(`/onboarding/steps/${path}`, body ?? {})); await Promise.all(TOUCHES.map((k) => qc.invalidateQueries({ queryKey: [k] }))); return v }
  // After a tick the next step opens by itself, so that somebody can simply go on.
  const goOn = () => { const now = qc.getQueryData<FullJourney>(key), n = now && nextOf(now.steps); setShown(n?.id ?? null); setFlip({}); if (at) setAt(null) }
  const phases = useMemo(() => j.phases.map((p, i) => ({ ...p, n: i + 1, steps: j.steps.filter((s) => s.phase === p.name) })), [j]), cur = phases.find((p) => p.steps.some((s) => s.id === next?.id)) ?? phases.find((p) => p.steps.some((s) => s.status === 'open'))
  const due = j.steps.filter((s) => s.mine && s.status === 'open' && s.due_on && new Date(s.due_on) <= new Date()), minutes = due.reduce((n, s) => n + (s.minutes ?? 0), 0)
  const title = mine ? (j.status === 'done' ? `Well done, ${first(j.name)}` : j.purpose === 'onboarding' ? `Welcome, ${first(j.name)}` : `${PURPOSE[j.purpose]}, step by step`) : j.name
  const line = j.status === 'done' ? `Finished${j.days != null ? ` after ${plural(j.days, 'day')}` : ''}` : j.status === 'ended' ? `Ended${j.ended_on ? ` on ${date(j.ended_on)}` : ''}${j.why ? `: ${j.why}` : ''}` : j.status === 'paused' ? 'Paused for now' : j.status === 'waiting' ? `Starts ${date(j.start_date)}. Begins as soon as ${j.email ?? 'they'} joined.` : `${dayWords(j)}${mine ? due.length ? `. ${plural(due.length, 'step')} for today${minutes ? `, about ${time(minutes)}` : ''}.` : next ? '. Nothing due today, but you can go on.' : '. Nothing for you right now.' : `, ${date(j.start_date)}`}`
  return <PageFrame title={title} crumbs={back ? [{ label: 'Onboarding', href: '/onboarding' }] : undefined} actions={<Actions j={j} />}>
    <div className="mx-auto grid max-w-5xl gap-8 lg:grid-cols-[minmax(0,1fr)_16rem]"><div className="grid min-w-0 content-start gap-6">
      {j.me.whole && <div className="flex items-center gap-4"><Ring value={share(j)} size={52} /><div className="min-w-0"><p className="text-base">{line}</p><p className="text-sm text-ink-2">{j.steps_done} of {plural(j.steps_total, 'step')} done{j.late > 0 && !mine && <span className="text-danger">, {j.late} late</span>}{!mine && j.plans.length > 0 && `. ${j.plans.map((p) => p.name).join(' and ')}`}</p></div></div>}
      {!j.me.whole && <p className="text-ink-2">{dayWords(j)}. These steps are for you; the rest is between {first(j.name)} and their buddy and manager.</p>}
      {live && !mine && j.gaps.length > 0 && <Gaps j={j} />}
      {j.status === 'done' && mine && <p className="flex items-center gap-2.5 rounded-lg bg-ok-soft px-3.5 py-3 text-sm"><PartyPopper aria-hidden className="size-4.5 shrink-0 text-ok" />That was everything. This page stays here if you want to look something up.</p>}
      {phases.map((p) => { const has = p.steps.some((s) => s.id === shown), over = p.total > 0 && p.done >= p.total, open = flip[p.name] ?? (p === cur || has), others = mine ? p.steps.filter((s) => s.who !== 'newcomer' && !s.mine) : [], list = p.steps.filter((s) => !others.includes(s))
        return <section key={p.name} data-item={p.name} className="min-w-0"><h2><button data-action="onboarding.journey.phase" aria-expanded={open} onClick={() => { if (has && open) setShown(null); setFlip({ ...flip, [p.name]: !open }) }} className="group flex w-full items-center gap-3 border-b border-line pb-2 text-left"><span className="min-w-0 flex-1"><span className={cn('text-base', over && 'text-ink-2')}>{p.name}</span>{p.day > today && p !== cur && <span className="ml-2 text-xs text-ink-2">{shortDate(new Date(new Date(`${j.start_date}T12:00`).getTime() + p.day * 86400000))}</span>}</span>{p.total > 0 && <span className="flex shrink-0 items-center gap-2 text-xs text-ink-2 tabular-nums"><Bar value={Math.round((p.done / p.total) * 100)} label={p.name} className="w-14 max-sm:hidden" />{p.done} of {p.total}</span>}<ChevronDown aria-hidden className={cn('size-4 shrink-0 text-ink-3 transition-transform', open && 'rotate-180')} /></button></h2>
          {open && <div className="pt-1.5">{p.ordered && live && <p className="py-1 text-xs text-ink-2">One after the other.</p>}<ol>{list.map((s, i) => <Line key={s.id} s={s} n={`${p.n}.${i + 1}`} j={j} mine={mine} next={s.id === next?.id} open={s.id === shown} onOpen={() => { setShown(shown === s.id ? null : s.id); if (at) setAt(null) }} send={send} onDone={goOn} />)}</ol>
            {others.length > 0 && <details className="mt-1 px-2 text-sm text-ink-2"><summary data-action="onboarding.journey.others" className="cursor-pointer py-1.5 text-xs">{plural(others.length, 'thing')} others do for you{others.every((s) => s.status === 'done') ? ', all done' : ''}</summary><ul className="grid gap-1.5 pb-2 pl-1">{others.map((s) => <li key={s.id} className="flex items-center gap-2.5"><Mark n="" status={s.status} /><span className="min-w-0 flex-1">{s.title}</span><Faces l={s.people} /></li>)}</ul></details>}</div>}
        </section> })}
      {!j.steps.length && <Empty title="No steps" body="Nothing here is for you." />}
      {j.can.lead && live && <AddStep j={j} />}
    </div>
    <aside className="grid content-start gap-6 max-lg:order-first max-lg:grid-cols-2 max-sm:grid-cols-1">
      {j.me.whole && (['buddy', 'manager'] as const).map((k) => j[k] && <Contact key={k} as={mine ? `Your ${k}` : k === 'buddy' ? 'Buddy' : 'Manager'} who={j[k]!} me={mine} />)}
      {!mine && j.me.whole && <div className="grid content-start gap-1.5 text-sm"><h2 className="text-sm">Plan</h2>{j.plans.map((p) => <p key={p.id} className="text-ink-2">{p.name}, version {p.version}{p.newer && <span className="block text-xs">A newer version is out. Whoever looks after the plan can bring {first(j.name)} along.</span>}</p>)}{(j.role || j.level) && <p className="text-ink-2">{[j.role, j.level].filter(Boolean).join(', ')}</p>}{j.note && <p className="text-ink-2 whitespace-pre-wrap">{j.note}</p>}</div>}
    </aside></div></PageFrame>
}
function Line({ s, n, j, mine, next, open, onOpen, send, onDone }: { s: View; n: string; j: FullJourney; mine: boolean; next: boolean; open: boolean; onOpen: () => void; send: Sent; onDone: () => void }) {
  const over = s.status === 'done' || s.status === 'skipped'
  return <li id={`step-${s.id}`} data-item={s.id} className={cn('rounded-lg', open && 'my-1 border border-line bg-surface')}><button data-action="onboarding.journey.step" aria-expanded={open} onClick={onOpen} className={cn('flex min-h-11 w-full items-center gap-3 rounded-lg px-2 py-1.5 text-left hover:bg-hover', open && 'px-3 py-2.5')}><Mark n={n} status={s.status} next={next} /><span className="sr-only">{over ? 'Done: ' : ''}</span>
    <span className="min-w-0 flex-1"><span className={cn('block text-sm', over ? 'text-ink-2' : 'font-medium')}>{s.title}{!s.required && <span className="ml-1.5 text-xs font-normal text-ink-2">optional</span>}</span>{!open && s.status === 'check' && <span className="block text-xs text-ink-2">{s.can.approve ? 'Needs your yes' : 'Waiting for a yes'}</span>}{!open && s.first && !over && <span className="block text-xs text-ink-2">After “{s.first.title}”</span>}</span>
    {s.open_questions > 0 && <span className="shrink-0 rounded-full bg-sunken px-1.5 text-xs">{plural(s.open_questions, 'question')}</span>}{!mine && s.who !== 'newcomer' && <Faces l={s.people} />}{!!s.minutes && !over && <span className="shrink-0 text-xs text-ink-2 max-sm:hidden">{time(s.minutes)}</span>}<DueOn on={s.due_on} late={s.late} done={over} /><KindIcon kind={s.kind} className="max-sm:hidden" /></button>
    {open && <div className="px-3 pt-1 pb-4 sm:pl-13"><StepBody s={s} j={j} send={send} onDone={onDone} /></div>}</li>
}
function Contact({ who, as, me }: { who: Face; as: string; me: boolean }) {
  const m = useMembers().data?.find((x) => x.user_id === who.id), st = m ? statusOf(m) : null
  return <div className="flex gap-3" data-item={who.id}><Pic who={who} size={36} /><div className="min-w-0 text-sm"><p className="text-xs text-ink-2">{as}</p><p className="font-medium">{who.name}</p>{who.title && <p className="text-ink-2">{who.title}</p>}{st && <p className="text-xs text-ink-2">{st.text}</p>}{me && <p className="mt-1 grid gap-0.5">{who.email && <a data-action="onboarding.contact.mail" href={`mailto:${who.email}`} className="flex items-center gap-1.5 truncate text-xs text-ink-2 hover:text-ink hover:underline"><Mail className="size-3.5 shrink-0" />{who.email}</a>}{who.phone && <a data-action="onboarding.contact.phone" href={`tel:${who.phone}`} className="flex items-center gap-1.5 text-xs text-ink-2 hover:text-ink hover:underline"><Phone className="size-3.5 shrink-0" />{who.phone}</a>}</p>}</div></div>
}
function Gaps({ j }: { j: FullJourney }) {
  const [edit, setEdit] = useState(false), people = j.gaps.some((g) => g.kind !== 'steps')
  return <div role="note" className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg bg-warn-soft px-3.5 py-2.5 text-sm"><span className="min-w-0 flex-1">{j.gaps.map((g) => <span key={g.kind + g.what} className="block">{g.text}.</span>)}</span>{j.can.lead && people && <Button data-action="onboarding.journey.fill" size="xs" onClick={() => setEdit(true)}>Choose somebody</Button>}{edit && <Edit j={j} onClose={() => setEdit(false)} />}</div>
}
const useChange = (j: FullJourney) => { const qc = useQueryClient(), router = useRouter(); return async (path: string, body?: unknown, method: 'post' | 'patch' = 'post') => { const v = await (method === 'patch' ? api.patch<FullJourney & { gone?: boolean }>(`/onboarding/journeys/${j.id}`, body) : api.post<FullJourney & { gone?: boolean }>(`/onboarding/journeys/${j.id}/${path}`, body ?? {})); if (v.gone) { toast('Handed on. You no longer follow this one.'); router.push('/onboarding') } await Promise.all(TOUCHES.map((k) => qc.invalidateQueries({ queryKey: [k] }))); return v } }
function Actions({ j }: { j: FullJourney }) {
  const [open, setOpen] = useState<'edit' | 'end' | 'log' | null>(null), send = useChange(j), live = ['waiting', 'active', 'paused'].includes(j.status), run = (f: Promise<unknown>) => void f.catch((e: Error) => toast.error(e.message)); if (!j.can.lead) return null
  return <>{j.status !== 'active' && <Pill>{STATE[j.status]}</Pill>}{live && <Button data-action="onboarding.journey.edit" onClick={() => setOpen('edit')}>People and dates</Button>}
    <Menu align="end" trigger={<Button data-action="onboarding.journey.more" size="icon" variant="ghost" icon={MoreHorizontal} aria-label="More" />} items={[j.user && { act: 'onboarding.journey.person', label: 'Open their profile', href: `/settings/people?q=${encodeURIComponent(j.name)}` }, { act: 'onboarding.journey.history', label: 'History', onSelect: () => setOpen('log') }, j.status === 'active' && { act: 'onboarding.journey.pause', label: 'Pause', onSelect: () => run(send('', { paused: true }, 'patch')) }, j.status === 'paused' && { act: 'onboarding.journey.go-on', label: 'Go on', onSelect: () => run(send('', { paused: false }, 'patch')) }, j.status === 'ended' && { act: 'onboarding.journey.reopen', label: 'Open it again', onSelect: () => run(send('reopen')) }, live && { act: 'onboarding.journey.end', label: 'End it', danger: true, onSelect: () => setOpen('end') }]} />
    {open === 'edit' && <Edit j={j} onClose={() => setOpen(null)} />}
    {open === 'end' && <Why danger title={`End this for ${first(j.name)}?`} action="End it" label="Why (optional)" onClose={() => setOpen(null)} go={(why) => send('end', { why })} />}
    {open === 'log' && <Dialog data-action="onboarding.journey.log" open onOpenChange={() => setOpen(null)} title="History" size="lg"><EventFeed type="onboarding_journey" id={j.id} /></Dialog>}</>
}
function Edit({ j, onClose }: { j: FullJourney; onClose: () => void }) {
  const send = useChange(j), [start, setStart] = useState(j.start_date), [buddy, setBuddy] = useState(j.buddy?.id ?? null), [manager, setManager] = useState(j.manager?.id ?? null), [note, setNote] = useState(j.note ?? ''), [busy, setBusy] = useState(false), [error, setError] = useState<ApiError | null>(null), err = (f: string) => (error?.field === f ? error.message : undefined)
  const save = async () => { setBusy(true); setError(null); try { await send('', { ...(start !== j.start_date ? { start_date: start } : {}), ...(buddy !== (j.buddy?.id ?? null) ? { buddy_id: buddy } : {}), ...(manager !== (j.manager?.id ?? null) ? { manager_id: manager } : {}), ...(note !== (j.note ?? '') ? { note: note || null } : {}) }, 'patch'); onClose() } catch (e) { setError(e as ApiError) } finally { setBusy(false) } }
  return <Dialog data-action="onboarding.edit-journey" open onOpenChange={onClose} title="People and dates" footer={<><Button data-action="onboarding.edit-journey.cancel" onClick={onClose}>Cancel</Button><Button data-action="onboarding.edit-journey.save" variant="primary" loading={busy} onClick={save}>Save</Button></>}><div className="grid gap-4">
    <FormField label={j.purpose === 'leaving' ? 'Last day' : 'First day'} hint={start !== j.start_date ? 'Open steps move along. Finished ones stay.' : undefined} error={err('start_date')}>{(p) => <Input {...p} data-action="onboarding.edit-journey.start" type="date" value={start} onChange={(e) => e.target.value && setStart(e.target.value)} />}</FormField>
    <FormField label="Buddy" hint="Their open steps go to the new buddy" error={err('buddy_id')}>{(p) => <RefPicker data-action="onboarding.edit-journey.buddy" {...p} resource="users" value={buddy} onChange={setBuddy} />}</FormField><FormField label="Manager" error={err('manager_id')}>{(p) => <RefPicker data-action="onboarding.edit-journey.manager" {...p} resource="users" value={manager} onChange={setManager} />}</FormField>
    <FormField label="Note" hint="Not shown to people who only help with a step">{(p) => <Textarea {...p} data-action="onboarding.edit-journey.note" value={note} onChange={(e) => setNote(e.target.value)} />}</FormField>{error && !error.field && <p role="alert" className="text-sm text-danger">{error.message}</p>}</div></Dialog>
}
function AddStep({ j }: { j: FullJourney }) {
  const [open, setOpen] = useState(false), send = useChange(j), [title, setTitle] = useState(''), [text, setText] = useState(''), [url, setUrl] = useState(''), [who, setWho] = useState('newcomer'), [user, setUser] = useState<string | null>(null), [due, setDue] = useState(''), [busy, setBusy] = useState(false), [error, setError] = useState<ApiError | null>(null)
  const save = async () => { setBusy(true); setError(null); try { await send('steps', { title, text, who, ...(url.trim() ? { url: url.trim() } : {}), ...(who === 'person' ? { user_id: user } : {}), ...(due ? { due_on: due } : {}) }); setOpen(false); setTitle(''); setText(''); setUrl('') } catch (e) { setError(e as ApiError) } finally { setBusy(false) } }
  return <div><Button data-action="onboarding.journey.add-step" variant="ghost" icon={Plus} onClick={() => setOpen(true)}>Add a step for {first(j.name)}</Button>{open && <Dialog data-action="onboarding.add-step" open onOpenChange={setOpen} title={`A step for ${first(j.name)}`} description="Only here. The plan stays as it is." footer={<><Button data-action="onboarding.add-step.cancel" onClick={() => setOpen(false)}>Cancel</Button><Button data-action="onboarding.add-step.save" variant="primary" disabled={!title.trim() || (who === 'person' && !user)} loading={busy} onClick={save}>Add</Button></>}><div className="grid gap-4">
    <FormField label="What there is to do" error={error?.field === 'title' ? error.message : undefined}>{(p) => <Input {...p} data-action="onboarding.add-step.title" autoFocus value={title} onChange={(e) => setTitle(e.target.value)} />}</FormField><FormField label="Details">{(p) => <Textarea {...p} data-action="onboarding.add-step.text" value={text} onChange={(e) => setText(e.target.value)} />}</FormField><FormField label="Link">{(p) => <Input {...p} data-action="onboarding.add-step.url" type="url" placeholder="https://" value={url} onChange={(e) => setUrl(e.target.value)} />}</FormField>
    <div className="grid grid-cols-2 gap-3"><FormField label="Who does it">{(p) => <Select {...p} data-action="onboarding.add-step.who" value={who} onChange={(v) => v && setWho(v)} options={[{ value: 'newcomer', label: first(j.name) }, { value: 'buddy', label: 'Buddy' }, { value: 'manager', label: 'Manager' }, { value: 'person', label: 'Somebody else' }]} />}</FormField><FormField label="By">{(p) => <Input {...p} data-action="onboarding.add-step.due" type="date" value={due} onChange={(e) => setDue(e.target.value)} />}</FormField></div>
    {who === 'person' && <FormField label="Who">{(p) => <RefPicker data-action="onboarding.add-step.user" {...p} resource="users" value={user} onChange={setUser} />}</FormField>}{error && error.field !== 'title' && <p role="alert" className="text-sm text-danger">{error.message}</p>}</div></Dialog>}</div>
}
/** The address in a notice or a list of tasks leads to the step where it stands. */
export function StepPage({ id }: { id: string }) {
  const router = useRouter(), [error, setError] = useState<unknown>(null); useEffect(() => { api.get<View>(`/onboarding/steps/${id}`).then((s) => router.replace(`/onboarding/journeys/${s.journey_id}?step=${id}`)).catch(setError) }, [id, router])
  return <PageFrame title="Onboarding">{error ? <Empty title="This step isn’t there" body="It was left out of the plan, or it isn’t for you." action={<Link data-action="onboarding.step-page.back" className="link" href="/onboarding">To onboarding</Link>} /> : <Rows n={4} />}</PageFrame>
}
