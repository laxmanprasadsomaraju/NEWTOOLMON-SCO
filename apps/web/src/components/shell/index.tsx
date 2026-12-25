'use client'
import { useQuery } from '@tanstack/react-query'
import { ChevronDown, ChevronRight, ChevronsUpDown, FolderOpen, LogOut, Menu as MenuIcon, Monitor, Moon, PanelLeftClose, PanelLeftOpen, Play, Plus, Search, Smile, Square, Sun, User } from 'lucide-react'
import { useTheme } from 'next-themes'
import Link from 'next/link'
import { usePathname, useRouter } from 'next/navigation'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { api, type Row } from '@/lib/api'
import { useAction, useCan, useList, useMe } from '@/lib/data'
import { cn, hm } from '@/lib/format'
import { useRealtime } from '@/lib/realtime'
import { Avatar, Button, Menu, Spinner, Tip } from '@/components/ui'
import { Icon } from '@/components/icon'
import { PageHelp, PageTip, Tour } from '@/components/help/page-guide'
import { CommandPalette } from './command'
import type { NavSettings } from '@/lib/user-settings'
import { useDesktopNotices } from '@/lib/desktop'
import { FOOT, NAV, type NavLink } from './nav'
import { Names } from './names'
import { SavedPages, SavePage, useSavedCount } from './saved-pages'

export type BoardLite = Row & { name: string; workspace_id: string; folder_id: string | null; icon: string; color: string; visibility: string; object_type_id?: string | null }
export const useBoards = () => useQuery({ queryKey: ['boards'], queryFn: () => api.get<{ data: BoardLite[] }>('/boards').then((r) => r.data) })
const openPalette = (mode: 'search' | 'create' = 'search') => window.dispatchEvent(new CustomEvent('ks:palette', { detail: mode }))
/** localStorage-backed flag that renders `initial` on the server. */
export function useStored(key: string, initial: boolean) { const [v, set] = useState(initial); useEffect(() => { try { const s = localStorage.getItem(key); if (s) set(s === '1') } catch { /* storage blocked */ } }, [key]); return [v, (n: boolean) => { set(n); try { localStorage.setItem(key, n ? '1' : '0') } catch { /* storage blocked */ } }] as const }

const linkCls = (on: boolean) => cn('flex h-7.5 items-center gap-2.5 rounded-md px-2 text-sm text-rail-ink-2 transition-colors hover:bg-rail-hover hover:text-rail-ink [&_svg]:size-4 [&_svg]:shrink-0', on && 'bg-rail-active font-medium text-rail-on hover:bg-rail-active hover:text-rail-on [&_svg]:text-rail-on!')
/** Always in reach at the bottom; the rest of what runs the organisation has its own section. */
const LAST = new Set(['/help', '/settings'])
function NavItem({ l, slim, badge }: { l: NavLink; slim: boolean; badge?: number }) {
  const path = usePathname(); const on = path === l.href || path.startsWith(`${l.href}/`)
  const a = <Link data-action={`nav.${l.href.slice(1).replace(/\//g, '-') || 'home'}`} href={l.href} aria-current={on ? 'page' : undefined} aria-label={slim ? l.label : undefined} className={cn(linkCls(on), slim && 'justify-center px-0')}><l.icon />{!slim && <span className="truncate">{l.label}</span>}{!!badge && !slim && <span className="ml-auto rounded-full bg-signal px-1.5 text-2xs font-semibold text-white">{badge > 99 ? '99+' : badge}</span>}</Link>
  return slim ? <Tip label={l.label} side="right">{a}</Tip> : a
}
function Section({ title, children, slim }: { title: string; children: ReactNode; slim: boolean }) {
  const [open, setOpen] = useStored(`ks:nav:${title}`, true)
  if (!title || slim) return <div className="grid gap-px">{children}</div>
  return <div><button data-action="shell.press" data-value={title} aria-expanded={open} onClick={() => setOpen(!open)} className="mt-3 mb-0.5 flex h-6 w-full items-center gap-1 px-2 text-xs font-medium text-rail-ink-2 hover:text-rail-ink">{title}<ChevronDown className={cn('size-3 transition-transform', !open && '-rotate-90')} /></button>{open && <div className="grid gap-px">{children}</div>}</div>
}
/** The kinds of things an organisation added itself, each leading to its records. */
function Objects() {
  const path = usePathname(), mine = (useBoards().data ?? []).filter((b) => b.object_type_id); if (!mine.length) return null
  return <Section title="Your objects" slim={false}>{mine.map((b) => <Link key={b.id} data-item={b.id} data-action="nav.object" href={`/boards/${b.id}`} aria-current={path === `/boards/${b.id}` ? 'page' : undefined} className={linkCls(path.startsWith(`/boards/${b.id}`))}><Icon name={b.icon} color={b.color} /><span className="truncate">{b.name}</span></Link>)}</Section>
}
function WorkspaceTree() {
  const ws = useList('workspaces', { limit: 200 }); const folders = useList('folders', { limit: 1000 }); const boards = useBoards(); const path = usePathname(); const can = useCan(); const [closed, setClosed] = useState<Set<string>>(new Set())
  const toggle = (id: string) => setClosed((s) => { const n = new Set(s); if (!n.delete(id)) n.add(id); return n })
  const board = (b: BoardLite, depth: number) => <Link key={b.id} data-item={b.id} data-action="nav.board" href={`/boards/${b.id}`} aria-current={path === `/boards/${b.id}` ? 'page' : undefined} className={linkCls(path.startsWith(`/boards/${b.id}`))} style={{ paddingLeft: 8 + depth * 12 }}><Icon name={b.icon} color={b.color} /><span className="truncate">{b.name}</span></Link>
  const group = (id: string, name: string, depth: number, kids: ReactNode) => <div key={id} data-item={id}><button data-action="nav.fold" aria-expanded={!closed.has(id)} onClick={() => toggle(id)} className={cn(linkCls(false), 'w-full')} style={{ paddingLeft: 8 + depth * 12 }}><ChevronRight className={cn('transition-transform', !closed.has(id) && 'rotate-90')} /><span className="truncate">{name}</span></button>{!closed.has(id) && kids}</div>
  const folder = (f: Row, depth: number): ReactNode => group(f.id, f.name, depth, <>{(folders.data?.data ?? []).filter((x) => x.parent_id === f.id).map((x) => folder(x, depth + 1))}{(boards.data ?? []).filter((b) => b.folder_id === f.id).map((b) => board(b, depth + 1))}</>)
  const all = boards.data ?? []; const workspaces = ws.data?.data ?? []; const orphans = all.filter((b) => !workspaces.some((w) => w.id === b.workspace_id))
  return <div className="mt-3"><div className="flex h-6 items-center px-2 text-xs font-medium text-rail-ink-2"><Link data-action="shell.workspaces" href="/boards" className="hover:text-rail-ink">Workspaces</Link>{can('work', true) && <Tip label="New board"><button data-action="shell.new-board" aria-label="New board" onClick={() => openPalette('create')} className="ml-auto grid size-5 place-items-center rounded hover:bg-rail-hover hover:text-rail-ink"><Plus className="size-3.5" /></button></Tip>}</div>{workspaces.map((w) => group(w.id, w.name, 0, <>{(folders.data?.data ?? []).filter((f) => f.workspace_id === w.id && !f.parent_id).map((f) => folder(f, 1))}{all.filter((b) => b.workspace_id === w.id && !b.folder_id).map((b) => board(b, 1))}</>))}{orphans.map((b) => board(b, 0))}</div>
}
export function TimerChip() {
  const can = useCan(); const cur = useQuery({ queryKey: ['time_entries', 'current'], queryFn: () => api.get<Row | null>('/time/current'), enabled: can('time', true) }); const [, tick] = useState(0); const e = cur.data?.id ? cur.data : null
  useEffect(() => { if (!e) return; const t = setInterval(() => tick((n) => n + 1), 15_000); return () => clearInterval(t) }, [e])
  const start = useAction(() => api.post('/time/start', {}), ['time_entries']); const stop = useAction(() => api.post('/time/stop'), ['time_entries', 'projects'])
  if (!can('time', true)) return null
  if (!e) return <Tip label="Start a timer"><Button data-action="shell.start-a-timer" variant="ghost" size="icon" aria-label="Start a timer" loading={start.isPending} onClick={() => start.mutate(undefined)}><Play /></Button></Tip>
  const mins = Math.max(0, (Date.now() - Date.parse(e.started_at)) / 60000)
  return <span className="flex h-7.5 items-center gap-2 rounded-full bg-accent-soft pr-1 pl-3 text-sm font-medium text-accent-ink"><Link data-action="shell.timer" href="/time" className="max-w-40 truncate hover:underline">{e._labels?.item_id ?? e._labels?.project_id ?? e.note ?? 'Timer'}</Link><span className="font-mono text-xs">{hm(mins)}</span><button data-action="shell.stop-timer" aria-label="Stop timer" onClick={() => stop.mutate(undefined)} disabled={stop.isPending} className="grid size-5.5 place-items-center rounded-full bg-accent text-on-accent hover:bg-accent-hover"><Square className="size-2.5 fill-current" /></button></span>
}
export function Shell({ children }: { children: ReactNode }) {
  const me = useMe(); const can = useCan(); const path = usePathname(); const router = useRouter(); const [slim, setSlim] = useStored('ks:slim', false); const [mobile, setMobile] = useState(false); const { theme, setTheme } = useTheme()
  const unread = useQuery({ queryKey: ['notifications', 'count'], queryFn: () => api.get<{ unread: number }>('/notifications?unread=true&limit=1').then((r) => r.unread), enabled: !!me.data })
  const logout = useAction(() => api.post('/auth/logout')); const switchOrg = useAction((org_id: string) => api.post('/auth/switch-org', { org_id }))
  useRealtime(); useEffect(() => setMobile(false), [path])
  const off = (me.data?.user.settings.nav as NavSettings | undefined)?.hidden ?? []; const saved = useSavedCount(); useDesktopNotices(unread.data)
  const nav = useMemo(() => NAV.map((s) => ({ ...s, links: s.links.filter((l) => (!l.needs || can(l.needs, l.write)) && !off.includes(l.href)) })).filter((s) => s.links.length), [me.data]) // eslint-disable-line react-hooks/exhaustive-deps
  const client = me.data?.role === 'guest', home = client && (path === '/home' || path === '/my-work'); useEffect(() => { if (home) router.replace('/portal') }, [home]) // eslint-disable-line react-hooks/exhaustive-deps
  if (!me.data || home) return <div className="grid h-dvh place-items-center"><Spinner /></div>
  const { user, org, orgs } = me.data, foot = FOOT.filter((l) => (!l.needs || can(l.needs, l.write)) && !off.includes(l.href)), manage = foot.filter((l) => !LAST.has(l.href)); const s = slim && !mobile
  return <div className="flex h-dvh overflow-hidden"><a data-action="shell.skip-to-content" href="#main" className="sr-only focus:not-sr-only focus:absolute focus:z-50 focus:bg-surface focus:p-2">Skip to content</a>
    {mobile && <button data-action="shell.close-menu" aria-label="Close menu" className="fixed inset-0 z-30 bg-black/40 md:hidden" onClick={() => setMobile(false)} />}
    <aside aria-label="Main" data-region="shell.sidebar" className={cn('no-print z-40 flex shrink-0 flex-col border-r border-rail-line bg-rail text-rail-ink transition-[width] max-md:fixed max-md:inset-y-0 max-md:left-0', s ? 'w-13' : 'w-60', !mobile && 'max-md:hidden')}>
      <div className="flex items-center gap-2 p-2.5"><Menu trigger={<button data-action="shell.switch-organisation" className={cn('flex h-9 min-w-0 flex-1 items-center gap-2 rounded-md text-left hover:bg-rail-hover', s ? 'justify-center' : 'px-1.5')} aria-label={`${org.name}, switch organisation`}><img src="/icon.svg" alt="" className="size-6 shrink-0" />{!s && <><span className="truncate text-sm font-semibold">{org.name}</span><ChevronsUpDown className="ml-auto size-3.5 text-rail-ink-2" /></>}</button>} items={[{ heading: 'Organisations' }, ...orgs.map((o) => ({ act: 'shell.option', label: o.name, checked: o.id === org.id, onSelect: () => o.id !== org.id && switchOrg.mutate(o.id, { onSuccess: () => location.assign('/home') }) }))]} /></div>
      <div className="px-2.5 pb-2"><button data-action="shell.search-or-jump-to" onClick={() => openPalette()} aria-label="Search or jump to" className={cn('flex h-8 w-full items-center gap-2 rounded-md border border-rail-line text-sm text-rail-ink-2 hover:bg-rail-hover', s ? 'justify-center' : 'px-2')}><Search className="size-4" />{!s && <>Search<kbd className="ml-auto font-mono text-2xs">⌘K</kbd></>}</button></div>
      <nav className="min-h-0 flex-1 overflow-y-auto px-2.5 pb-3">{client && me.data.portal && <NavItem l={{ href: '/portal', label: 'Everything shared with me', icon: FolderOpen }} slim={s} />}{nav.map((g) => <Section key={g.title} title={g.title} slim={s}>{g.links.map((l) => <NavItem key={l.href} l={l} slim={s} badge={l.href === '/inbox' ? unread.data : undefined} />)}</Section>)}{!s && saved > 0 && <Section title="Saved pages" slim={false}><SavedPages linkCls={linkCls} /></Section>}{!s && can('work') && <><Objects /><WorkspaceTree /></>}{manage.length > 0 && <Section title="Manage" slim={s}>{manage.map((l) => <NavItem key={l.href} l={l} slim={s} />)}</Section>}</nav>
      <div className="grid gap-px border-t border-rail-line p-2.5">{foot.filter((l) => LAST.has(l.href)).map((l) => <NavItem key={l.href} l={l} slim={s} />)}</div>
    </aside>
    <div className="flex min-w-0 flex-1 flex-col"><header data-region="shell.top-bar" className="no-print flex h-11 shrink-0 items-center gap-1.5 border-b border-line bg-surface px-3"><Button data-action="shell.open-menu" variant="ghost" size="icon" className="md:hidden" aria-label="Open menu" onClick={() => setMobile(true)}><MenuIcon /></Button><Button data-action="shell.expand-sidebar" variant="ghost" size="icon" className="max-md:hidden" aria-label={slim ? 'Expand sidebar' : 'Collapse sidebar'} onClick={() => setSlim(!slim)}>{slim ? <PanelLeftOpen /> : <PanelLeftClose />}</Button><div className="flex-1" /><TimerChip />{me.data.modules.some((m) => m.write) && <Button data-action="shell.new" variant="ghost" icon={Plus} onClick={() => openPalette('create')}>New</Button>}<SavePage /><PageHelp />
      <Menu align="end" trigger={<button data-action="shell.your-account" aria-label="Your account" className="ml-1 rounded-full"><Avatar name={user.name} src={user.avatar_url} color={user.color} size={26} /></button>} items={[{ heading: user.email }, { act: 'shell.set-status', label: 'Set your status', icon: Smile, onSelect: () => router.push('/settings/profile') }, { act: 'shell.profile-and-security', label: 'Profile & security', icon: User, onSelect: () => router.push('/settings/profile') }, 'separator', { act: 'shell.light', label: 'Light', icon: Sun, checked: theme === 'light', onSelect: () => setTheme('light') }, { act: 'shell.dark', label: 'Dark', icon: Moon, checked: theme === 'dark', onSelect: () => setTheme('dark') }, { act: 'shell.match-system', label: 'Match system', icon: Monitor, checked: theme === 'system', onSelect: () => setTheme('system') }, 'separator', { act: 'shell.sign-out', label: 'Sign out', icon: LogOut, onSelect: () => logout.mutate(undefined, { onSettled: () => location.assign('/login') }) }]} /></header><PageTip />
      <main id="main" data-region="page" className="min-h-0 flex-1 overflow-hidden">{children}</main></div><CommandPalette /><Tour /><Names /></div>
}
