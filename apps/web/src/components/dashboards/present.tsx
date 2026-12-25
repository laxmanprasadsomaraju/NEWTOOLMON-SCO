'use client'
import { ChevronLeft, ChevronRight, Pause, Play, X } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { useQueryClient } from '@tanstack/react-query'
import type { Box } from '@/lib/grid'
import { slides } from '@/lib/slides'
import type { DashFilters, Widget } from '@/lib/widgets'
import { IconButton, Select } from '@/components/ui'
import { Grid } from './grid'
import { Tile } from './tile'

const EVERY = [10, 20, 30, 60]
/** A dashboard for a wall or a meeting: one screen at a time, turning by itself, with fresh figures every round. */
export function Present({ name, widgets, filters, onClose }: { name: string; widgets: Widget[]; filters: DashFilters; onClose: () => void }) {
  const root = useRef<HTMLDivElement>(null), qc = useQueryClient(), [at, setAt] = useState(0), [on, setOn] = useState(true), [every, setEvery] = useState(20), [size, setSize] = useState({ w: 1280, h: 720 }), out = useRef(onClose); useEffect(() => { out.current = onClose })
  const pages = useMemo(() => slides(widgets.map(({ id, x, y, w, h }): Box => ({ id, x, y, w, h })), (id) => { const w = widgets.find((x) => x.id === id); return w?.type === 'text' && w.w > 8 && w.h < 2 }), [widgets]), n = pages.length, page = pages[at % Math.max(1, n)] ?? []
  useEffect(() => { const el = root.current!; void el.requestFullscreen?.().catch(() => {}); el.focus(); const f = () => { if (!document.fullscreenElement) out.current() }, r = () => setSize({ w: el.clientWidth, h: el.clientHeight - 64 }); const o = new ResizeObserver(r); o.observe(el); document.addEventListener('fullscreenchange', f); return () => { o.disconnect(); document.removeEventListener('fullscreenchange', f); if (document.fullscreenElement === el) void document.exitFullscreen() } }, [])
  useEffect(() => { if (!on) return; const t = setTimeout(() => { if (at + 1 >= n) void qc.invalidateQueries({ predicate: (q) => q.queryKey.includes('widget') }); setAt((at + 1) % Math.max(1, n)) }, every * 1000); return () => clearTimeout(t) }, [on, at, n, every, qc])
  const go = (d: number) => setAt((x) => (x + d + n) % Math.max(1, n)), rows = Math.max(1, ...page.map((b) => b.y + b.h)), k = Math.max(0.5, Math.min(2.4, size.h / (rows * 88), size.w / 900))
  // On the page itself, so it covers every pane when the browser won't go full screen.
  return createPortal(<div ref={root} tabIndex={-1} role="dialog" aria-modal aria-label={`${name}, presentation`} data-region="dashboards.present" className="fixed inset-0 z-50 flex flex-col bg-bg outline-none" onKeyDown={(e) => { if (e.key === 'ArrowRight' || e.key === 'PageDown') go(1); else if (e.key === 'ArrowLeft' || e.key === 'PageUp') go(-1); else if (e.key === ' ' && e.target === e.currentTarget) { e.preventDefault(); setOn(!on) } else if (e.key === 'Escape') onClose() }}>
    <header className="flex h-14 shrink-0 items-center gap-2 px-6"><h1 className="min-w-0 flex-1 truncate text-lg">{name}</h1><span aria-live="polite" className="text-sm text-ink-2">{at + 1} of {n}</span><IconButton data-action="dashboards.present.previous" label="Previous" icon={ChevronLeft} onClick={() => go(-1)} /><IconButton data-action="dashboards.present.pause" label={on ? 'Pause' : 'Turn by itself'} icon={on ? Pause : Play} onClick={() => setOn(!on)} /><IconButton data-action="dashboards.present.next" label="Next" icon={ChevronRight} onClick={() => go(1)} /><Select data-action="dashboards.present.every" aria-label="Seconds per screen" className="h-7.5 w-32 max-sm:hidden" value={String(every)} options={EVERY.map((s) => ({ value: String(s), label: `${s} seconds` }))} onChange={(v) => v && setEvery(Number(v))} /><IconButton data-action="dashboards.present.close" label="Close" icon={X} onClick={onClose} /></header>
    {on && <div aria-hidden key={`${at}${every}`} className="h-0.5 origin-left bg-accent motion-reduce:hidden" style={{ animation: `turn ${every}s linear both` }} />}
    <div className="min-h-0 flex-1 overflow-auto px-6 pt-3"><div style={{ zoom: k }}><Grid key={at} boxes={page} editable={false} onLayout={() => {}} titleOf={() => ''}>{(id) => { const w = widgets.find((x) => x.id === id); return w && <Tile widget={w} filters={filters} handle={null} editable={false} onEdit={() => {}} onCopy={() => {}} onDelete={() => {}} /> }}</Grid></div></div></div>, document.body)
}
