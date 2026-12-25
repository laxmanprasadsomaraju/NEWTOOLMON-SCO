import { useEffect } from 'react'
/** Press G, then one of these. C opens the list of things to create. */
export const GO: Record<string, { href: string; label: string }> = { h: { href: '/home', label: 'Home' }, i: { href: '/inbox', label: 'Inbox' }, m: { href: '/my-work', label: 'My work' }, t: { href: '/time', label: 'Time' }, b: { href: '/boards', label: 'Boards' }, p: { href: '/projects', label: 'Projects' }, d: { href: '/docs', label: 'Docs' }, r: { href: '/reports', label: 'Reports' }, s: { href: '/settings', label: 'Settings' } }
export function useGoKeys(open: (href: string) => void, on: boolean) {
  useEffect(() => {
    if (!on) return; let since = 0
    const key = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey || e.repeat || (e.target as HTMLElement).closest?.('input,textarea,select,[contenteditable=true],[role=dialog],[role=menu],[role=listbox],[role=gridcell]')) return
      const k = e.key.toLowerCase(), to = Date.now() - since < 1500 ? GO[k] : undefined; since = 0
      // Taken before the page sees it: S after G is Settings, not Snooze.
      if (to) { e.preventDefault(); e.stopImmediatePropagation(); open(to.href) } else if (k === 'g' && !e.shiftKey) since = Date.now(); else if (k === 'c' && !e.shiftKey) { e.preventDefault(); dispatchEvent(new CustomEvent('ks:palette', { detail: 'create' })) }
    }
    addEventListener('keydown', key, true); return () => removeEventListener('keydown', key, true)
  }, [open, on])
}
