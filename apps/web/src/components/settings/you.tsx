'use client'
import { useQuery } from '@tanstack/react-query'
import { Copy } from 'lucide-react'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { useAction, useMe } from '@/lib/data'
import { ago } from '@/lib/format'
import { until, STATUSES, type Status } from '@/lib/presence'
import { useUserSetting, type NavSettings } from '@/lib/user-settings'
import { FOOT, NAV } from '@/components/shell/nav'
import { Button, Confirm, FormField, Input, Select, Skeleton, Switch } from '@/components/ui'
import { Panel, Setting, Tick } from './parts'

const ENDS = [{ value: '', label: 'Until I change it' }, { value: 'hour', label: 'For an hour' }, { value: 'today', label: 'Today' }, { value: 'week', label: 'This week' }]
export function StatusPanel() {
  const me = useMe().data!, now = me.user.settings.status as Status | null | undefined, live = now && !(now.until && Date.parse(now.until) < Date.now()) ? now : null
  const [kind, setKind] = useState<Status['kind'] | null>(live?.kind ?? null), [note, setNote] = useState(live?.note ?? ''), [end, setEnd] = useState('')
  const save = useAction((status: Status | null) => api.patch('/auth/me', { settings: { status } }), ['me', 'members'], true)
  return <Panel title="Your status" body="Colleagues see it beside your name. Approved time off shows by itself."><form className="grid items-end gap-3 sm:grid-cols-[11rem_1fr_11rem]" onSubmit={(e) => { e.preventDefault(); if (kind) save.mutate({ kind, note: note.trim() || null, until: until(end) }, { onSuccess: () => toast.success('Status set') }) }}>
    <FormField label="Status">{(p) => <Select data-action="settings.you.status" {...p} placeholder="None" value={kind} options={STATUSES} onChange={(v) => v && setKind(v as Status['kind'])} />}</FormField><FormField label="Note">{(p) => <Input data-action="settings.you.status-note" {...p} value={note} maxLength={80} placeholder="Back at three" onChange={(e) => setNote(e.target.value)} />}</FormField><FormField label="How long">{(p) => <Select data-action="settings.you.status-until" {...p} value={end} options={ENDS} onChange={(v) => setEnd(v ?? '')} />}</FormField>
    <div className="flex gap-2 sm:col-span-3"><Button data-action="settings.you.set-status" type="submit" variant="primary" disabled={!kind} loading={save.isPending}>Set status</Button>{live && <Button data-action="settings.you.clear-status" onClick={() => save.mutate(null, { onSuccess: () => { setKind(null); setNote('') } })}>Clear</Button>}</div>{save.error && <p role="alert" className="text-sm text-danger sm:col-span-3">{save.error.message}</p>}</form></Panel>
}
type Feed = { on: boolean; created_at?: string; read_at?: string | null }
export function CalendarPanel() {
  const may = useMe().data?.policy?.links !== false, q = useQuery({ queryKey: ['calendar-feed'], queryFn: () => api.get<Feed>('/calendar-feed') }), [url, setUrl] = useState<string | null>(null), [ask, setAsk] = useState<'new' | 'off' | null>(null)
  const make = useAction(() => api.post<{ url: string }>('/calendar-feed'), ['calendar-feed']), stop = useAction(() => api.del('/calendar-feed'), ['calendar-feed']), go = () => make.mutate(undefined, { onSuccess: (r) => { setUrl(r.url); setAsk(null) } })
  if (!q.data) return <Panel title="Your calendar"><Skeleton className="h-16" /></Panel>
  return <Panel title="Your calendar" body="See your due dates, bookings, meetings and time off in Google Calendar, Outlook or Apple Calendar. Those programs fetch the address by themselves, some only every few hours.">
    {url ? <div className="grid gap-2"><div className="flex gap-2"><Input data-action="settings.you.calendar-address" aria-label="Calendar address" readOnly value={url} className="font-mono text-xs" onFocus={(e) => e.target.select()} /><Button data-action="settings.you.copy-calendar-address" icon={Copy} onClick={() => navigator.clipboard.writeText(url).then(() => toast.success('Address copied'), () => toast.error('Select the address and copy it yourself'))}>Copy</Button></div><p className="text-sm text-ink-2">In your calendar program choose “From URL” or “Subscribe” and paste it. Copy it now: it isn’t shown again. Anyone who has it can read your calendar.</p></div>
      : !may && !q.data.on ? <p className="text-sm text-ink-2">Your organisation doesn’t allow public links, and a calendar address is one.</p>
        : <div className="flex flex-wrap items-center gap-2">{q.data.on && <p className="mr-2 text-sm text-ink-2">{q.data.read_at ? `Last read ${ago(q.data.read_at)}.` : 'Not read by a calendar yet.'}</p>}{may && <Button data-action="settings.you.make-calendar-address" loading={make.isPending} onClick={() => (q.data.on ? setAsk('new') : go())}>{q.data.on ? 'Make a new address' : 'Make my calendar address'}</Button>}{q.data.on && <Button data-action="settings.you.stop-calendar" onClick={() => setAsk('off')}>Stop</Button>}</div>}
    <Confirm data-action="settings.you.confirm-calendar" open={!!ask} onOpenChange={() => setAsk(null)} title={ask === 'off' ? 'Stop your calendar address?' : 'Make a new address?'} body="Calendars that use the current address stop getting updates." action={ask === 'off' ? 'Stop' : 'Make a new one'} loading={make.isPending || stop.isPending} onConfirm={() => (ask === 'off' ? stop.mutate(undefined, { onSuccess: () => { setAsk(null); setUrl(null) } }) : go())} /></Panel>
}
/** Each person's own sidebar. Hidden pages stay reachable through search. */
export function SidebarPanel() {
  const [nav, save] = useUserSetting<NavSettings>('nav'), hidden = nav.hidden ?? [], groups = [...NAV.filter((g) => g.title), { title: 'At the bottom', links: FOOT }]
  return <Panel title="Your sidebar" body="Untick what you don’t use. You still find it through search."><div className="grid gap-x-8 gap-y-5 sm:grid-cols-3">{groups.map((g) => <fieldset key={g.title} data-item={g.title}><legend className="mb-1.5 text-sm font-medium text-ink-2">{g.title}</legend><div className="grid gap-1.5">{g.links.filter((l) => l.href !== '/settings').map((l) => <span key={l.href} data-item={l.href}><Tick data-action="settings.you.sidebar" label={l.label} checked={!hidden.includes(l.href)} onChange={(on) => save({ hidden: on ? hidden.filter((x) => x !== l.href) : [...hidden, l.href] })} /></span>)}</div></fieldset>)}</div></Panel>
}
/** Kept per device, because the browser asks for permission per device. */
export function DesktopPanel() {
  const [state, set] = useState<'off' | 'on' | 'blocked' | 'none' | null>(null)
  useEffect(() => { set(!('Notification' in window) ? 'none' : Notification.permission === 'denied' ? 'blocked' : Notification.permission === 'granted' && localStorage.getItem('ks:desktop') === '1' ? 'on' : 'off') }, [])
  const turn = async (on: boolean) => { if (!on) { localStorage.setItem('ks:desktop', '0'); return set('off') } const p = await Notification.requestPermission(); if (p !== 'granted') return set(p === 'denied' ? 'blocked' : 'off'); localStorage.setItem('ks:desktop', '1'); set('on'); try { new Notification('Notifications are on', { body: 'You will hear from Keystead here while it is open in a tab.', icon: '/icon.svg' }) } catch { /* some phones only allow this from an installed app */ } }
  return <Panel title="On this device"><Setting label="Show notifications on the desktop" hint={state === 'blocked' ? 'Your browser blocks them for this site. Allow them in the site settings beside the address.' : state === 'none' ? 'This browser can’t show them.' : 'New inbox entries pop up while Keystead is open in a tab that you aren’t looking at.'}><Switch data-action="settings.you.desktop-notifications" label="Show notifications on the desktop" checked={state === 'on'} disabled={state === null || state === 'blocked' || state === 'none'} onChange={(v) => void turn(v)} /></Setting></Panel>
}
