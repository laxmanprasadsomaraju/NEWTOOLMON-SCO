'use client'
/** Shows the permanent name of whatever is under the pointer, for people who map the product: tours, analytics, automation, support. */
import { Copy, Download, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { download } from '@/lib/csv'
import { Button, IconButton } from '@/components/ui'

export type Named = { page: string; region: string | null; item: string | null; id: string; value: string | null; label: string; selector: string }
export const showNames = () => window.dispatchEvent(new Event('ks:names'))
const near = (e: Element, a: string) => e.closest(`[${a}]`)?.getAttribute(a) ?? null, q = (s: string) => s.replace(/["\\]/g, '\\$&')
/** Where a control sits, from the page down, and the selector that finds it again. */
export function nameOf(e: Element): Named | null {
  const c = e.closest<HTMLElement>('[data-action]'); if (!c) return null
  const id = c.dataset.action!, value = c.dataset.value ?? null, item = near(c, 'data-item'), text = c.getAttribute('aria-label') ?? (c as HTMLInputElement).placeholder ?? c.textContent ?? ''
  const own = `[data-action="${q(id)}"]${value === null ? '' : `[data-value="${q(value)}"]`}`
  return { page: document.body.dataset.page ?? '', region: near(c, 'data-region'), item, id, value, label: text.trim().replace(/\s+/g, ' ').slice(0, 120), selector: item === null ? own : c.dataset.item === item ? `${own}[data-item="${q(item)}"]` : `[data-item="${q(item)}"] ${own}` }
}
const seen = () => [...document.querySelectorAll<HTMLElement>('[data-action]')].filter((e) => !e.closest('[data-names]') && e.getClientRects().length > 0).map((e) => nameOf(e)!)

export function Names() {
  const [on, setOn] = useState(false), [at, setAt] = useState<{ n: Named; r: DOMRect } | null>(null)
  useEffect(() => { const go = () => setOn(true); addEventListener('ks:names', go); return () => removeEventListener('ks:names', go) }, [])
  useEffect(() => {
    if (!on) return setAt(null)
    const inside = (e: Event) => e.target instanceof Element && !e.target.closest('[data-names]')
    const move = (e: Event) => { const c = inside(e) ? (e.target as Element).closest('[data-action]') : null; setAt(c ? { n: nameOf(c)!, r: c.getBoundingClientRect() } : null) }
    const stop = (e: Event) => { if (inside(e)) { e.preventDefault(); e.stopPropagation() } }
    const pick = (e: Event) => { stop(e); if (!inside(e)) return; const n = nameOf(e.target as Element); if (n) void navigator.clipboard.writeText(n.selector).then(() => toast(`Copied ${n.id}`), () => toast.error('Copying was blocked by the browser')) }
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); setOn(false) } }
    addEventListener('pointerover', move, true); addEventListener('focusin', move, true); addEventListener('pointerdown', stop, true); addEventListener('click', pick, true); addEventListener('keydown', key, true)
    return () => { removeEventListener('pointerover', move, true); removeEventListener('focusin', move, true); removeEventListener('pointerdown', stop, true); removeEventListener('click', pick, true); removeEventListener('keydown', key, true) }
  }, [on])
  if (!on) return null
  const n = at?.n
  return <div data-names className="no-print">
    {at && <div aria-hidden className="pointer-events-none fixed z-[70] rounded-md outline-2 outline-offset-2 outline-info" style={{ left: at.r.left, top: at.r.top, width: at.r.width, height: at.r.height }} />}
    <div role="status" data-region="shell.names" className="fixed inset-x-0 bottom-4 z-[71] mx-auto flex w-[min(720px,calc(100vw-24px))] items-center gap-3 rounded-xl border border-line-strong bg-raised px-4 py-2.5 shadow-2">
      <div className="min-w-0 flex-1 text-sm">{n ? <><p className="truncate font-mono font-medium">{n.id}{n.value !== null && <span className="text-ink-3"> = {n.value}</span>}</p><p className="truncate text-xs text-ink-2">{[n.page, n.region, n.item && `item ${n.item}`].filter(Boolean).join(' / ')}</p></> : <><p className="font-medium">Point at a control to see its name</p><p className="text-xs text-ink-2">Click to copy its selector. Names stay the same when wording or layout changes.</p></>}</div>
      <Button data-action="shell.names.download" icon={Download} onClick={() => download(`names${(document.body.dataset.page ?? '').replace(/[^a-z0-9]+/gi, '-')}.json`, JSON.stringify(seen(), null, 2), 'application/json')}>This page</Button>
      <IconButton data-action="shell.names.copy-page" label="Copy this page's name" icon={Copy} onClick={() => void navigator.clipboard.writeText(document.body.dataset.page ?? '').then(() => toast('Page name copied'), () => toast.error('Copying was blocked by the browser'))} />
      <IconButton data-action="shell.names.close" label="Stop showing names" icon={X} onClick={() => setOn(false)} />
    </div></div>
}
