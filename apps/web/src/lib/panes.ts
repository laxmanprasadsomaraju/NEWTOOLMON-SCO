'use client'
import { createContext, useContext } from 'react'
import { create } from 'zustand'
import { uuid } from './uuid'

/** Pages stay open as tabs. A tab can show more pages beside its first one; only the first is in the address bar. */
export type Beside = { id: string; href: string; title: string; back: string[] }
export type OpenTab = { id: string; href: string; title: string; pinned?: boolean; used: number; beside: Beside[] }
export type Seen = { href: string; title: string }
type State = { key: string | null; tabs: OpenTab[]; active: string | null; recent: Seen[]; focus: string; ratio: number }
export const MAX_TABS = 12, MAX_BESIDE = 2
export const pathOf = (href: string) => href.split(/[?#]/)[0]!
export const usePanes = create<State>(() => ({ key: null, tabs: [], active: null, recent: [], focus: 'main', ratio: 0.5 }))
const get = usePanes.getState
function put(patch: Partial<State>) {
  usePanes.setState(patch); const s = get(); if (!s.key) return
  const v = JSON.stringify({ tabs: s.tabs, active: s.active, recent: s.recent, ratio: s.ratio })
  try { sessionStorage.setItem(s.key, v); localStorage.setItem(s.key, v) } catch { /* storage blocked */ }
}
const tabOf = (href: string, title = ''): OpenTab => ({ id: uuid(), href, title, used: Date.now(), beside: [] })
let fresh = false
/** The next page to arrive gets a tab of its own instead of replacing the one in front. */
export const inNewTab = () => { fresh = true }

/** This window's tabs after a reload; in a new window, the ones last used on this device. */
export function restore(key: string, href: string) {
  if (get().key === key) return
  let s: Partial<State> = {}; try { s = JSON.parse(sessionStorage.getItem(key) ?? localStorage.getItem(key) ?? '{}') } catch { /* unreadable: start empty */ }
  const ok = Array.isArray(s.tabs) ? s.tabs.filter((t) => typeof t?.id === 'string' && /^\/(?!\/)/.test(t.href) && Array.isArray(t.beside)) : []
  usePanes.setState({ key, tabs: ok, active: ok.some((t) => t.id === s.active) ? s.active! : null, recent: Array.isArray(s.recent) ? s.recent : [], ratio: typeof s.ratio === 'number' ? s.ratio : 0.5, focus: 'main' })
  if (ok.length && !ok.some((t) => pathOf(t.href) === pathOf(href))) fresh = true
  arrive(href)
}
export function forget() { const k = get().key; usePanes.setState({ key: null, tabs: [], active: null, recent: [] }); try { if (k) { sessionStorage.removeItem(k); localStorage.removeItem(k) } } catch { /* storage blocked */ } }

/** The address changed: show it in the tab that has this page, in a new one if asked for, else in the one in front. */
export function arrive(href: string) {
  const s = get(), path = pathOf(href), now = Date.now(), front = s.tabs.find((t) => t.id === s.active), has = front && pathOf(front.href) === path ? front : s.tabs.find((t) => pathOf(t.href) === path), own = fresh; fresh = false
  if (has) return put({ active: has.id, tabs: s.tabs.map((t) => t.id === has.id ? { ...t, href, used: now } : t) })
  if (front && !own && !front.pinned) return put({ tabs: s.tabs.map((t) => t.id === front.id ? { ...t, href, title: '', used: now } : t) })
  const t = tabOf(href), at = front ? s.tabs.indexOf(front) + 1 : s.tabs.length; let tabs = [...s.tabs.slice(0, at), t, ...s.tabs.slice(at)]
  if (tabs.length > MAX_TABS) { const old = tabs.filter((x) => !x.pinned && x.id !== t.id).sort((a, b) => a.used - b.used)[0]; if (old) tabs = tabs.filter((x) => x.id !== old.id) }
  put({ tabs, active: t.id })
}
export const setTitle = (id: string, title: string) => {
  const s = get(), t = s.tabs.find((x) => x.id === id); if (!t || !title) return
  const recent = [{ href: t.href, title }, ...s.recent.filter((r) => pathOf(r.href) !== pathOf(t.href))].slice(0, 12)
  if (t.title !== title || s.recent[0]?.href !== t.href) put({ tabs: s.tabs.map((x) => x.id === id ? { ...x, title } : x), recent })
}
export const pin = (id: string) => put({ tabs: get().tabs.map((t) => t.id === id ? { ...t, pinned: !t.pinned } : t).sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned)) })
export function moveTab(id: string, to: number) { const s = get(), t = s.tabs.find((x) => x.id === id); if (!t) return; const rest = s.tabs.filter((x) => x.id !== id); rest.splice(Math.max(0, Math.min(rest.length, to)), 0, t); put({ tabs: rest.sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned)) }) }
/** Closes tabs and says which page to show next, when the one in front was among them. */
export function closeTabs(ids: string[]): string | null {
  const s = get(), tabs = s.tabs.filter((t) => !ids.includes(t.id)); if (tabs.some((t) => t.id === s.active)) { put({ tabs }); return null }
  const next = [...tabs].sort((a, b) => b.used - a.used)[0]; put({ tabs, active: next?.id ?? null }); if (!next) fresh = true; return next?.href ?? '/home'
}

const edit = (f: (b: Beside[]) => Beside[]) => { const s = get(); put({ tabs: s.tabs.map((t) => t.id === s.active ? { ...t, beside: f(t.beside) } : t) }) }
/** Shows a page next to the one in front. With no room left it takes the place of the last one. */
export function openBeside(href: string, title = '', room = MAX_BESIDE) {
  edit((b) => { const same = b.find((p) => pathOf(p.href) === pathOf(href)); if (same) return b.map((p) => p === same ? { ...p, href } : p); const p = { id: uuid(), href, title, back: [] }; return [...b.slice(0, Math.max(0, Math.min(MAX_BESIDE, room) - 1)), p] })
  const s = get(), p = s.tabs.find((t) => t.id === s.active)?.beside.find((x) => pathOf(x.href) === pathOf(href)); if (p) usePanes.setState({ focus: p.id })
}
export const closeBeside = (id: string) => { edit((b) => b.filter((p) => p.id !== id)); usePanes.setState({ focus: 'main' }) }
export const goBeside = (id: string, href: string, push: boolean) => edit((b) => b.map((p) => p.id !== id || p.href === href ? p : { ...p, href, title: pathOf(p.href) === pathOf(href) ? p.title : '', back: push ? [...p.back, p.href].slice(-30) : p.back }))
export const backBeside = (id: string) => edit((b) => b.map((p) => p.id === id && p.back.length ? { ...p, href: p.back.at(-1)!, back: p.back.slice(0, -1), title: '' } : p))
export const titleBeside = (id: string, title: string) => { const s = get(), p = s.tabs.find((t) => t.id === s.active)?.beside.find((x) => x.id === id); if (p && title && p.title !== title) edit((b) => b.map((x) => x.id === id ? { ...x, title } : x)) }
/** The page beside becomes the first one and the other way round. Returns what the address bar has to show. */
export function swap(id: string): string | null { const s = get(), t = s.tabs.find((x) => x.id === s.active), p = t?.beside.find((x) => x.id === id); if (!t || !p) return null; const had = { href: t.href, title: t.title }; put({ tabs: s.tabs.map((x) => x.id === t.id ? { ...x, href: p.href, title: p.title, beside: x.beside.map((y) => y.id === id ? { ...y, ...had, back: [] } : y) } : x) }); return p.href }
export const setRatio = (ratio: number) => put({ ratio: Math.max(0.25, Math.min(0.75, ratio)) })

/** Where this page is: the address bar, or the pane it is shown in. Pages use this instead of `location` and `history`. */
export type Place = { id: string; href: () => string; go: (href: string, push: boolean) => void }
export const PaneContext = createContext<Place | null>(null)
const main: Place = { id: 'main', href: () => location.href, go: (href, push) => window.history[push ? 'pushState' : 'replaceState'](null, '', href) }
export const usePlace = () => useContext(PaneContext) ?? main
/** Whether keys pressed anywhere belong to this page and not to the one beside it. */
export const inFront = (p: Place) => get().focus === p.id

/** Where a page docks its side panel, when there is room for one beside the content. */
export const DockContext = createContext<HTMLElement | null>(null)
