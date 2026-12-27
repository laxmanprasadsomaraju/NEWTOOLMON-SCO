'use client'
import { useContext, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode, type RefObject } from 'react'
import { cn } from '@/lib/format'
import { Page } from '@/components/charts'
import { cellAt, COLS, compact, moveBox, resizeBox, type Box } from '@/lib/grid'
const ROW = 76, SPACE = { compact: 8, normal: 12, roomy: 20 } as const
export type Handle = { onPointerDown: (e: PointerEvent) => void; onKeyDown: (e: KeyboardEvent) => void; tabIndex: number; role: string; 'aria-label': string; className: string }
/**
 * Tiles on a 12-column grid. Drag the header or a corner; with a handle focused, arrows move and Shift+arrows resize.
 * Under 720 px the grid becomes one column and layout can't be changed.
 */
export function Grid({ boxes, editable, onLayout, children, titleOf, guest, cell: spot }: { /** Something carried here from outside, shown where it would land. */ guest?: Omit<Box, 'id'> | null; /** Filled in with what finds the cell under a pointer; null while the grid is one column. */ cell?: RefObject<((at: { x: number; y: number }, w: number) => { x: number; y: number } | null) | null>; boxes: Box[]; editable: boolean; onLayout: (b: Box[]) => void; titleOf: (id: string) => string; children: (id: string, handle: Handle | null) => ReactNode }) {
  const GAP = SPACE[useContext(Page).density ?? 'normal'], root = useRef<HTMLDivElement>(null), [width, setWidth] = useState(0), [draft, setDraft] = useState<Box[] | null>(null), [live, setLive] = useState<{ id: string; dx: number; dy: number; mode: 'move' | 'size' } | null>(null), now = useRef<Box[] | null>(null), stop = useRef<() => void>(() => {})
  useLayoutEffect(() => { const el = root.current!, ro = new ResizeObserver(() => setWidth(el.clientWidth)); ro.observe(el); setWidth(el.clientWidth); return () => ro.disconnect() }, [])
  useEffect(() => () => stop.current(), [])
  const base = compact(boxes), shown = draft ?? (guest ? moveBox([...base, { id: 'new', ...guest }], 'new', guest.x, guest.y) : base), narrow = width > 0 && width < 720, cell = (width + GAP) / COLS
  useEffect(() => { if (spot) spot.current = (at, w) => (narrow || !width ? null : cellAt(at, root.current!.getBoundingClientRect(), GAP, ROW, w)); return () => { if (spot) spot.current = null } }, [spot, narrow, width, GAP])
  const start = (id: string, mode: 'move' | 'size') => (e: PointerEvent) => {
    if (e.button !== 0 || !editable || (mode === 'move' && (e.target as HTMLElement).closest('button,a,input,[role=menu]'))) return
    e.preventDefault(); const x0 = e.clientX, y0 = e.clientY, scroller = root.current!.closest<HTMLElement>('[data-region="page.content"], [data-scroll]'), s0 = scroller?.scrollTop ?? 0, b = base.find((x) => x.id === id)!; let last = e.nativeEvent as globalThis.PointerEvent, frame = 0
    const paint = () => { const dx = last.clientX - x0, dy = last.clientY - y0 + ((scroller?.scrollTop ?? 0) - s0), cx = Math.round(dx / cell), cy = Math.round(dy / (ROW + GAP)); now.current = mode === 'move' ? moveBox(base, id, b.x + cx, b.y + cy) : resizeBox(base, id, b.w + cx, b.h + cy); setDraft(now.current); setLive({ id, dx, dy, mode }) }
    const tick = () => { if (scroller) { const r = scroller.getBoundingClientRect(), d = last.clientY > r.bottom - 40 ? 10 : last.clientY < r.top + 40 ? -10 : 0; if (d) { scroller.scrollTop += d; paint() } } frame = requestAnimationFrame(tick) }
    const onMove = (ev: globalThis.PointerEvent) => { last = ev; paint() }, end = (keep: boolean) => () => { cancelAnimationFrame(frame); removeEventListener('pointermove', onMove); removeEventListener('pointerup', up); removeEventListener('pointercancel', cancel); removeEventListener('keydown', esc); if (keep && now.current) onLayout(now.current); now.current = null; setDraft(null); setLive(null) }
    const up = end(true), cancel = end(false), esc = (ev: globalThis.KeyboardEvent) => { if (ev.key === 'Escape') cancel() }
    addEventListener('pointermove', onMove); addEventListener('pointerup', up); addEventListener('pointercancel', cancel); addEventListener('keydown', esc); stop.current = cancel; frame = requestAnimationFrame(tick)
  }
  const keys = (id: string) => (e: KeyboardEvent) => {
    const d = ({ ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] } as Record<string, [number, number]>)[e.key]; if (!d || e.target !== e.currentTarget) return
    e.preventDefault(); const b = base.find((x) => x.id === id)!
    if (e.shiftKey) return onLayout(resizeBox(base, id, b.w + d[0], b.h + d[1]))
    // Vertical steps jump past the neighbour, since tiles always close up.
    const over = base.filter((o) => o.id !== id && o.x < b.x + b.w && b.x < o.x + o.w), next = d[1] > 0 ? over.filter((o) => o.y >= b.y + b.h).sort((p, q) => p.y - q.y)[0] : over.filter((o) => o.y < b.y).sort((p, q) => q.y - p.y)[0]
    onLayout(moveBox(base, id, b.x + d[0], d[1] ? (next ? (d[1] > 0 ? next.y + next.h - b.h : next.y) : b.y) : b.y))
  }
  const handle = (id: string): Handle | null => (editable && !narrow ? { onPointerDown: start(id, 'move'), onKeyDown: keys(id), tabIndex: 0, role: 'group', 'aria-label': `${titleOf(id)}. Arrow keys move, Shift and arrow keys resize.`, className: 'cursor-grab touch-none active:cursor-grabbing' } : null)
  // The same elements as below, so a tile keeps what it has open when a panel makes the page narrow.
  if (narrow) return <div ref={root} className="grid grid-cols-[minmax(0,1fr)]" style={{ gap: GAP }}>{null}{base.map((b) => <div key={b.id} data-widget={b.id} style={{ height: b.h * (ROW + GAP) }}>{null}<div className="h-full">{children(b.id, null)}{null}</div></div>)}</div>
  const height = Math.max(0, ...shown.map((b) => b.y + b.h)) * (ROW + GAP); const px = (b: Box) => ({ left: b.x * cell, top: b.y * (ROW + GAP), width: b.w * cell - GAP, height: b.h * (ROW + GAP) - GAP })
  // A sheet as wide as the tiles, so none is cut off; the printer makes it fit its paper. On paper the tiles flow, so a page ends between them.
  const sheet = Math.round(width + 96)
  return <div ref={root} className="relative print:grid print:h-auto! print:grid-cols-12 print:gap-3" style={{ height, gridAutoRows: ROW }}>{width > 0 && <style>{`@page { size: ${sheet}px ${Math.round(sheet / 1.414)}px; margin: 24px }`}</style>}{width > 0 && shown.map((b) => { if (b.id === 'new') return <div key="new" aria-hidden data-region="dashboards.landing" className="absolute rounded-lg border-2 border-dashed border-accent bg-accent-soft/50" style={px(b)} />; const on = live?.id === b.id, from = base.find((x) => x.id === b.id) ?? b, o = px(from), s = px(b); const pos = on ? live.mode === 'move' ? { ...o, left: o.left + live.dx, top: o.top + live.dy } : { ...o, width: Math.max(cell, o.width + live.dx), height: Math.max(ROW, o.height + live.dy) } : s
    return <div key={b.id} data-widget={b.id} className="print:contents">{on && <div aria-hidden className="absolute rounded-lg border-2 border-dashed border-accent bg-accent-soft/50" style={s} />}<div className={cn('group/tile absolute break-inside-avoid print:static', on ? 'z-20 opacity-90 select-none' : (live || guest) && 'transition-[left,top,width,height] duration-150')} style={{ ...pos, gridColumn: `${b.x + 1} / span ${b.w}`, gridRow: `${b.y + 1} / span ${b.h}` }}>{children(b.id, handle(b.id))}{editable && <div aria-hidden onPointerDown={start(b.id, 'size')} className="no-print absolute right-0 bottom-0 size-5 cursor-nwse-resize touch-none opacity-0 group-hover/tile:opacity-100"><span className="absolute right-1.5 bottom-1.5 size-2 border-r-2 border-b-2 border-ink-3" /></div>}</div></div> })}</div>
}
