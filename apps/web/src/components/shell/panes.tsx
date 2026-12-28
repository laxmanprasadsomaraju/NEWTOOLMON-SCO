'use client'
import { ArrowLeft, ArrowLeftRight, Columns2, Copy, ExternalLink, Layers, PanelRight, Pin, PinOff, Plus, SquareStack, X } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { AppRouterContext } from 'next/dist/shared/lib/app-router-context.shared-runtime'
import { NavigationPromisesContext, PathnameContext, PathParamsContext, SearchParamsContext } from 'next/dist/shared/lib/hooks-client-context.shared-runtime'
import { Component, Suspense, useCallback, useContext, useEffect, useMemo, useRef, useState, type MouseEvent, type ReactNode } from 'react'
import { toast } from 'sonner'
import { cn } from '@/lib/format'
import { backBeside, closeBeside, closeTabs, DockContext, goBeside, inNewTab, MAX_BESIDE, moveTab, openBeside, PaneContext, pathOf, pin, setRatio, setTitle, swap, titleBeside, usePanes, type Beside, type OpenTab, type Place } from '@/lib/panes'
import { Button, Empty, ErrorState, IconButton, Menu, MenuAt, Skeleton, Tip, type MenuItem } from '@/components/ui'
import { iconFor, match, nameFor, ownName } from './routes'
const named = (href: string, title: string) => (ownName(href) && title) || nameFor(href)

const NARROW = 420
/** How many pages fit beside the one in front on this screen. */
const roomFor = () => Math.min(MAX_BESIDE, Math.floor((document.getElementById('main')?.parentElement?.clientWidth ?? innerWidth) / NARROW) - 1)
const askFor = (how: 'tab' | 'beside') => window.dispatchEvent(new CustomEvent('ks:palette', { detail: how }))
const local = (href: string | null | undefined) => { if (!href) return null; const u = new URL(href, location.href); return u.origin === location.origin && match(u.pathname) ? u.pathname + u.search + u.hash : null }

/** Opens pages where they are wanted: in a new tab here, or next to what is open. */
export function useOpen() {
  const router = useContext(AppRouterContext)
  return useMemo(() => {
    const tab = (href: string) => { inNewTab(); router?.push(href) }
    return { tab, beside: (href: string, title?: string) => { const room = roomFor(); if (room < 1 || !match(href)) return tab(href); openBeside(href, title, room) } }
  }, [router])
}

/** The heading a page shows is its name in the tab. Read from the page, so no page has to say it twice. Where the name can be typed in the heading, it is what the field says. */
function useHeading(el: HTMLElement | null, href: string, done: (t: string) => void) {
  const save = useRef(done); save.current = done
  useEffect(() => {
    if (!el) return; const read = () => { const h = el.querySelector('h1'), typed = h?.querySelector<HTMLInputElement | HTMLTextAreaElement>('input, textarea')?.value.trim(); if (typed) return save.current(typed.slice(0, 80)); const w = h && document.createTreeWalker(h, NodeFilter.SHOW_TEXT); let n: Node | null; while (w && (n = w.nextNode())) { const t = n.textContent?.trim(); if (t) return save.current(t.slice(0, 80)) } }
    const soon = [150, 500, 1200, 2500].map((ms) => setTimeout(read, ms)), later = setInterval(read, 4000); return () => { soon.forEach(clearTimeout); clearInterval(later) }
  }, [el, href])
}

/** A page's own space: its content, and room at the side for the panel it opens. */
function Room({ children, onEl }: { children: ReactNode; onEl?: (el: HTMLElement | null) => void }) {
  const [box, setBox] = useState<HTMLElement | null>(null), [dock, setDock] = useState<HTMLElement | null>(null), [wide, setWide] = useState(false)
  useEffect(() => { if (!box) return; const o = new ResizeObserver(([e]) => setWide(e!.contentRect.width >= 940)); o.observe(box); return () => o.disconnect() }, [box])
  return <DockContext value={wide ? dock : null}><div ref={setBox} className="flex h-full min-w-0"><div data-pane ref={onEl} className="h-full min-w-0 flex-1 overflow-hidden">{children}</div><div ref={setDock} className="h-full max-w-[60%] shrink-0" /></div></DockContext>
}
class Catch extends Component<{ children: ReactNode; at: string }, { error: Error | null; at: string }> {
  state = { error: null as Error | null, at: this.props.at }
  static getDerivedStateFromError(error: Error) { return { error } }
  static getDerivedStateFromProps(p: { at: string }, s: { error: Error | null; at: string }) { return p.at === s.at ? null : { error: null, at: p.at } }
  render() { return this.state.error ? <ErrorState error={this.state.error} retry={() => this.setState({ error: null })} /> : this.props.children }
}

/** A second page next to the first. It is the real page: it has its own address, links and Back, and shares the data already loaded. */
function SidePane({ p }: { p: Beside }) {
  const real = useContext(AppRouterContext)!, m = useMemo(() => match(p.href), [p.href]), here = useRef(p.href), [el, setEl] = useState<HTMLElement | null>(null), focus = usePanes((s) => s.focus === p.id), Icon = iconFor(p.href); here.current = p.href
  const go = useCallback((href: string, push: boolean) => { const to = local(new URL(href, location.origin + here.current).href); if (to) goBeside(p.id, to, push); else if (push) real.push(href); else real.replace(href) }, [p.id, real])
  const place = useMemo<Place>(() => ({ id: p.id, href: () => location.origin + here.current, go }), [p.id, go]), router = useMemo(() => ({ ...real, push: (h: string) => go(h, true), replace: (h: string) => go(h, false), back: () => backBeside(p.id), forward: () => {}, prefetch: () => {} }), [real, go, p.id])
  const query = p.href.split('#')[0]!.split('?')[1] ?? '', params = useMemo(() => new URLSearchParams(query), [query])
  useHeading(el, p.href, (t) => titleBeside(p.id, named(p.href, t)))
  // Links are handled by the framework for the address bar; here they move this pane.
  const click = (e: MouseEvent) => { const a = (e.target as HTMLElement).closest?.('a'); if (!a || e.defaultPrevented || e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || a.target === '_blank' || a.hasAttribute('download')) return; const to = local(a.getAttribute('href')); if (to) { e.preventDefault(); go(to, true) } }
  const mine = () => { if (usePanes.getState().focus !== p.id) usePanes.setState({ focus: p.id }) }
  return <section data-item={p.id} data-region="shell.beside" aria-label={`Beside: ${named(p.href, p.title)}`} onPointerDownCapture={mine} onFocusCapture={mine} onClickCapture={click} className="flex min-w-0 flex-1 flex-col border-l border-line">
    <header className={cn('flex h-9 shrink-0 items-center gap-1 border-b border-line pr-1.5 pl-2 text-sm', focus ? 'bg-sunken text-ink' : 'text-ink-2')}>{p.back.length > 0 && <IconButton data-action="shell.beside.back" label="Back" icon={ArrowLeft} onClick={() => backBeside(p.id)} />}<Icon className="ml-1 size-4 shrink-0 text-ink-3" /><span className="min-w-0 flex-1 truncate font-medium">{named(p.href, p.title)}</span>
      <IconButton data-action="shell.beside.swap" label="Swap sides" icon={ArrowLeftRight} onClick={() => { const h = swap(p.id); if (h) real.push(h) }} /><IconButton data-action="shell.beside.to-tab" label="Open as its own tab" icon={SquareStack} onClick={() => { const h = p.href; closeBeside(p.id); inNewTab(); real.push(h) }} /><IconButton data-action="shell.beside.close" label="Close this side" icon={X} onClick={() => closeBeside(p.id)} /></header>
    <div className="min-h-0 flex-1"><PaneContext value={place}><AppRouterContext value={router as typeof real}><NavigationPromisesContext value={null}><PathnameContext value={pathOf(p.href)}><SearchParamsContext value={params}><PathParamsContext value={m?.params ?? {}}>
      <Room onEl={setEl}>{m ? <Catch at={p.href}><Suspense fallback={<div className="grid gap-3 p-6"><Skeleton className="h-8 w-1/2" /><Skeleton className="h-48" /></div>}>{m.def.render(m.params)}</Suspense></Catch> : <Empty title="This page opens on its own" action={<Button data-action="shell.beside.open-here" onClick={() => real.push(p.href)}>Open it</Button>} />}</Room>
    </PathParamsContext></SearchParamsContext></PathnameContext></NavigationPromisesContext></AppRouterContext></PaneContext></div></section>
}

/** The page of the address bar with everything opened beside it. */
export function Panes({ children, href }: { children: ReactNode; href: string }) {
  const tab = usePanes((s) => s.tabs.find((t) => t.id === s.active)), ratio = usePanes((s) => s.ratio), row = useRef<HTMLDivElement>(null), [el, setEl] = useState<HTMLElement | null>(null), [room, setRoom] = useState<number>(MAX_BESIDE), [over, setOver] = useState(false), drag = useRef(false), open = useOpen()
  useHeading(el, href, (t) => { if (tab) setTitle(tab.id, named(href, t)) })
  useEffect(() => { const r = row.current; if (!r) return; const o = new ResizeObserver(([e]) => setRoom(Math.min(MAX_BESIDE, Math.floor(e!.contentRect.width / NARROW) - 1))); o.observe(r); return () => o.disconnect() }, [])
  const share = (tab?.beside.length ?? 0) > 1 && room > 1 ? ratio * 0.76 : ratio, beside = (tab?.beside ?? []).slice(0, Math.max(0, room)), mine = () => { if (usePanes.getState().focus !== 'main') usePanes.setState({ focus: 'main' }) }
  const carries = (e: React.DragEvent) => e.dataTransfer.types.includes('text/x-ks-page')
  return <div ref={row} className="relative flex min-h-0 flex-1" onDragOver={(e) => { if (!carries(e) || room < 1) return; const r = row.current!.getBoundingClientRect(), right = e.clientX > r.left + r.width * 0.6; setOver(right); if (right) e.preventDefault() }} onDragLeave={(e) => { if (!row.current?.contains(e.relatedTarget as Node)) setOver(false) }} onDrop={(e) => { setOver(false); if (!carries(e)) return; e.preventDefault(); const h = e.dataTransfer.getData('text/x-ks-page'); if (h) open.beside(h) }}>
    <main id="main" data-region="page" tabIndex={-1} onPointerDownCapture={mine} onFocusCapture={mine} style={beside.length ? { flexGrow: share, flexBasis: 0 } : { flexGrow: 1, flexBasis: 0 }} className="min-h-0 min-w-0 overflow-hidden outline-none"><Room onEl={setEl}>{children}</Room></main>
    {beside.length > 0 && <><span role="separator" aria-orientation="vertical" aria-label="Width of the two sides" aria-valuenow={Math.round(ratio * 100)} aria-valuemin={25} aria-valuemax={75} tabIndex={0} onKeyDown={(e) => { const d = { ArrowLeft: -0.05, ArrowRight: 0.05 }[e.key]; if (d) { e.preventDefault(); setRatio(ratio + d) } }} onDoubleClick={() => setRatio(0.5)} onPointerDown={(e) => { e.preventDefault(); drag.current = true; e.currentTarget.setPointerCapture(e.pointerId) }} onPointerMove={(e) => { if (!drag.current) return; const r = row.current!.getBoundingClientRect(); setRatio((e.clientX - r.left) / r.width) }} onPointerUp={() => { drag.current = false }} onPointerCancel={() => { drag.current = false }} className="relative z-10 -mr-1 w-1 shrink-0 cursor-col-resize touch-none hover:bg-accent focus-visible:bg-accent" />
      <div style={{ flexGrow: 1 - share, flexBasis: 0 }} className="flex min-w-0">{beside.map((p) => <SidePane key={p.id} p={p} />)}</div></>}
    {over && <div aria-hidden className="pointer-events-none absolute inset-y-0 right-0 z-20 grid w-2/5 place-items-center border-l-2 border-accent bg-accent-soft/80 text-sm font-medium">Open beside</div>}
  </div>
}

/** Everything open, along the top. Pages from the sidebar and from search get a tab; links inside a page move that tab. */
export function TabStrip() {
  const { tabs, active } = usePanes(), router = useRouter(), open = useOpen(), [menu, setMenu] = useState<{ x: number; y: number; t: OpenTab } | null>(null), front = useRef<HTMLDivElement>(null), dragged = useRef<string | null>(null)
  const close = useCallback((ids: string[]) => { const h = closeTabs(ids); if (h) router.push(h) }, [router]), name = (t: OpenTab) => named(t.href, t.title)
  // A tab grows when its page has told its name, and the strip shrinks when something opens beside it: the active one stays in sight.
  useEffect(() => { const e = front.current; if (!e) return; const show = () => e.scrollIntoView({ block: 'nearest', inline: 'nearest' }); show(); const o = new ResizeObserver(show); o.observe(e); if (e.parentElement) o.observe(e.parentElement); return () => o.disconnect() }, [active, tabs.length])
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (!e.altKey || e.ctrlKey || e.metaKey || (e.target as HTMLElement).closest?.('input,textarea,select,[contenteditable=true],[role=dialog]')) return; const s = usePanes.getState(), i = s.tabs.findIndex((t) => t.id === s.active), n = /^Digit([1-9])$/.exec(e.code)
      const to = n ? s.tabs[Number(n[1]) - 1] : e.code === 'BracketRight' ? s.tabs[(i + 1) % s.tabs.length] : e.code === 'BracketLeft' ? s.tabs[(i - 1 + s.tabs.length) % s.tabs.length] : null
      if (to) { e.preventDefault(); if (to.id !== s.active) router.push(to.href) } else if (e.code === 'KeyW' && s.active) { e.preventDefault(); if (s.focus !== 'main') closeBeside(s.focus); else close([s.active]) } else if (e.code === 'KeyT') { e.preventDefault(); askFor('tab') } else if (e.code === 'KeyB') { e.preventDefault(); askFor('beside') }
    }; addEventListener('keydown', key); return () => removeEventListener('keydown', key)
  }, [router, close])
  const options = (t: OpenTab): MenuItem[] => { const i = tabs.indexOf(t); return [{ act: 'shell.tab.open-beside', label: 'Open beside', icon: Columns2, disabled: t.id === active, onSelect: () => open.beside(t.href, t.title) }, { act: 'shell.tab.pin', label: t.pinned ? 'Unpin' : 'Pin', icon: t.pinned ? PinOff : Pin, onSelect: () => pin(t.id) }, { act: 'shell.tab.copy-link', label: 'Copy link', icon: Copy, onSelect: () => { void navigator.clipboard.writeText(location.origin + t.href); toast('Link copied') } }, { act: 'shell.tab.browser-tab', label: 'Open in a browser tab', icon: ExternalLink, onSelect: () => window.open(t.href, '_blank', 'noopener') }, 'separator', { act: 'shell.tab.move-left', label: 'Move left', disabled: i <= 0, onSelect: () => moveTab(t.id, i - 1) }, { act: 'shell.tab.move-right', label: 'Move right', disabled: i >= tabs.length - 1, onSelect: () => moveTab(t.id, i + 1) }, 'separator', { act: 'shell.tab.close', label: 'Close', icon: X, onSelect: () => close([t.id]) }, { act: 'shell.tab.close-others', label: 'Close the others', disabled: tabs.length < 2, onSelect: () => close(tabs.filter((x) => x.id !== t.id && !x.pinned).map((x) => x.id)) }] }
  return <><nav aria-label="Open pages" data-region="shell.tabs" className="flex min-w-0 flex-1 items-center gap-1 self-stretch max-md:hidden"><div className="flex min-w-0 items-center gap-0.5 overflow-x-auto [scrollbar-width:none]">{tabs.map((t) => { const on = t.id === active, Icon = iconFor(t.href), side = t.beside.length
      return <div key={t.id} ref={on ? front : undefined} data-item={t.id} draggable onDragStart={(e) => { dragged.current = t.id; e.dataTransfer.setData('text/x-ks-page', t.href); e.dataTransfer.effectAllowed = 'move' }} onDragEnd={() => { dragged.current = null }} onDragOver={(e) => { if (dragged.current && dragged.current !== t.id) e.preventDefault() }} onDrop={(e) => { if (dragged.current) { e.preventDefault(); e.stopPropagation(); moveTab(dragged.current, tabs.indexOf(t)) } }} onAuxClick={(e) => { if (e.button === 1) { e.preventDefault(); close([t.id]) } }} onContextMenu={(e) => { e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY, t }) }} className={cn('group/t flex h-7.5 shrink-0 items-center rounded-md text-sm', on ? 'bg-active font-medium text-ink' : 'text-ink-2 hover:bg-hover')}>
        <button data-action="shell.tab.open" data-value={t.href} aria-current={on ? 'page' : undefined} title={name(t)} onClick={() => !on && router.push(t.href)} onDoubleClick={() => pin(t.id)} className={cn('flex h-full max-w-44 items-center gap-1.5 rounded-md pl-2', t.pinned ? 'pr-2' : 'pr-0.5')}><Icon className="size-3.5 shrink-0 text-ink-3" /><span className="truncate">{name(t)}</span>{side > 0 && <Columns2 className="size-3 shrink-0 text-ink-3" aria-label="With a page beside it" />}</button>
        {t.pinned ? <Pin className="mr-2 size-3 text-ink-3" aria-label="Pinned" /> : <button data-action="shell.tab.close-this" data-value={t.href} aria-label={`Close ${name(t)}`} onClick={() => close([t.id])} className={cn('mr-1 grid size-5 place-items-center rounded text-ink-3 hover:bg-hover hover:text-ink focus-visible:opacity-100', !on && 'opacity-0 group-hover/t:opacity-100')}><X className="size-3" /></button>}</div> })}</div>
      <Tip label="Open another page in a tab (Alt T)"><Button data-action="shell.tab.add" variant="ghost" size="icon" aria-label="Open another page in a tab" onClick={() => askFor('tab')}><Plus /></Button></Tip><Tip label="Show a page beside this one (Alt B)"><Button data-action="shell.beside.add" variant="ghost" size="icon" aria-label="Show a page beside this one" onClick={() => askFor('beside')}><PanelRight /></Button></Tip></nav>
    <div className="flex-1 md:hidden"><Menu trigger={<Button data-action="shell.tabs.list" variant="ghost" aria-label={`${tabs.length} open pages`} icon={Layers}>{tabs.length}</Button>} items={[{ heading: 'Open pages' }, ...tabs.map((t) => ({ act: 'shell.tabs.go', label: name(t), checked: t.id === active, onSelect: () => router.push(t.href) })), 'separator', { act: 'shell.tabs.close-front', label: 'Close this page', icon: X, disabled: !active, onSelect: () => active && close([active]) }]} /></div>
    <MenuAt at={menu} items={menu ? options(menu.t) : []} onClose={() => setMenu(null)} /></>
}

/** Alt-click opens a link in a tab here, Shift-click beside; a right click on any link offers both. */
export function useLinks() {
  const open = useOpen(), [menu, setMenu] = useState<{ x: number; y: number; href: string; title: string } | null>(null), find = (e: MouseEvent) => { const a = (e.target as HTMLElement).closest?.('a'); return a && !a.isContentEditable && !a.closest('[contenteditable=true]') ? { a, href: local(a.getAttribute('href')) } : null }
  const onClickCapture = (e: MouseEvent) => { if (e.button || e.metaKey || e.ctrlKey || (!e.altKey && !e.shiftKey)) return; const l = find(e); if (!l?.href) return; e.preventDefault(); e.stopPropagation(); if (e.shiftKey) open.beside(l.href, l.a.textContent?.trim().slice(0, 80)); else open.tab(l.href) }
  const onContextMenu = (e: MouseEvent) => { if (e.defaultPrevented || e.shiftKey) return; const l = find(e); if (!l?.href) return; e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY, href: l.href, title: l.a.textContent?.trim().slice(0, 80) ?? '' }) }
  const node = <MenuAt at={menu} onClose={() => setMenu(null)} items={menu ? [{ act: 'link.beside', label: 'Open beside', icon: Columns2, shortcut: 'Shift click', onSelect: () => open.beside(menu.href, menu.title) }, { act: 'link.tab', label: 'Open in a new tab', icon: Plus, shortcut: 'Alt click', onSelect: () => open.tab(menu.href) }, { act: 'link.browser-tab', label: 'Open in a browser tab', icon: ExternalLink, onSelect: () => window.open(menu.href, '_blank', 'noopener') }, 'separator', { act: 'link.copy', label: 'Copy link', icon: Copy, onSelect: () => { void navigator.clipboard.writeText(location.origin + menu.href); toast('Link copied') } }] : []} />
  return { onClickCapture, onContextMenu, node }
}
