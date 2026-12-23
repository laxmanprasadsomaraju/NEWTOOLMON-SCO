'use client'
import { useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react'
import { dragSpan, place, type DragMode, type Span } from '@/lib/planner'
import { cn, shortDate } from '@/lib/format'

/** Bar on a day scale. Drag to move, drag an edge to resize, or use ←/→ (with Shift for the end date). Changes are reported once, on release. */
export function SpanBar({ id, span, from, days, unit, color, dashed, label, top = 0, height = 26, disabled, onChange, onOpen, children, overRow }: {
  id?: string; span: Span; from: string; days: number; /** width of a day in px */ unit: number; color?: string; dashed?: boolean; label: string; top?: number; height?: number; disabled?: boolean
  onChange: (s: Span, row?: string) => void; onOpen: () => void; children?: ReactNode; /** reports the row (data-row) under the pointer while moving */ overRow?: (row: string | null) => void
}) {
  const [live, setLive] = useState<Span | null>(null); const drag = useRef<{ x: number; y: number; mode: DragMode; row: string | null; moved: boolean } | null>(null); const shown = live ?? span; const p = place(shown, from, days); if (!p) return null
  const rowAt = (e: PointerEvent) => (overRow ? (document.elementsFromPoint(e.clientX, e.clientY).map((x) => (x as HTMLElement).closest<HTMLElement>('[data-row]')).find(Boolean)?.dataset.row ?? null) : null)
  const down = (mode: DragMode) => (e: PointerEvent<HTMLElement>) => { if (disabled || e.button) return; e.stopPropagation(); e.currentTarget.setPointerCapture(e.pointerId); drag.current = { x: e.clientX, y: e.clientY, mode, row: rowAt(e), moved: false } }
  const move = (e: PointerEvent) => { const d = drag.current; if (!d) return; const by = Math.round((e.clientX - d.x) / unit); if (!d.moved && Math.abs(e.clientX - d.x) + Math.abs(e.clientY - d.y) < 4) return; d.moved = true; setLive(dragSpan(span, d.mode, by)); if (d.mode === 'move') overRow?.(rowAt(e)) }
  const up = (e: PointerEvent) => { const d = drag.current; drag.current = null; overRow?.(null); if (!d) return; if (!d.moved) { setLive(null); return onOpen() } const n = dragSpan(span, d.mode, Math.round((e.clientX - d.x) / unit)); const to = d.mode === 'move' ? rowAt(e) : d.row; setLive(null); if (n.start_date !== span.start_date || n.end_date !== span.end_date || to !== d.row) onChange(n, to && to !== d.row ? to : undefined) }
  const cancel = () => { drag.current = null; setLive(null); overRow?.(null) }
  const key = (e: KeyboardEvent) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onOpen() } else if (e.key === 'Escape' && drag.current) cancel(); else if (!disabled && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) { e.preventDefault(); e.stopPropagation(); onChange(dragSpan(span, e.shiftKey ? 'end' : 'move', e.key === 'ArrowLeft' ? -1 : 1)) } }
  const edge = 'absolute inset-y-0 w-2 touch-none cursor-ew-resize opacity-0 group-hover/bar:opacity-100 bg-black/15 dark:bg-white/25'
  return <div data-action="planner.span-bar.to" data-value={id} role="button" tabIndex={0} aria-label={`${label}, ${shortDate(shown.start_date)} to ${shortDate(shown.end_date)}`} title={`${label}\n${shortDate(shown.start_date)} – ${shortDate(shown.end_date)}`} onKeyDown={key} onPointerDown={down('move')} onPointerMove={move} onPointerUp={up} onPointerCancel={cancel}
    style={{ left: p.at * unit + 1, width: Math.max(6, p.len * unit - 2), top, height, '--c': color ?? 'var(--accent)' } as CSSProperties} className={cn('group/bar absolute z-[1] flex touch-none items-center overflow-hidden border bg-[color-mix(in_oklab,var(--c)_22%,var(--surface))] border-[color-mix(in_oklab,var(--c)_55%,var(--surface))] px-2 text-xs font-medium text-ink select-none', p.startsBefore ? 'rounded-l-none' : 'rounded-l-md', p.endsAfter ? 'rounded-r-none' : 'rounded-r-md', dashed && 'border-dashed bg-surface', !disabled && 'cursor-grab', live && 'z-10 cursor-grabbing opacity-90 shadow-2')}>
    <span className="truncate">{children ?? label}</span>{!disabled && <>{!p.startsBefore && <span aria-hidden className={cn(edge, 'left-0')} onPointerDown={down('start')} />}{!p.endsAfter && <span aria-hidden className={cn(edge, 'right-0')} onPointerDown={down('end')} />}</>}</div>
}
