'use client'
import { uuid } from '@/lib/uuid'
import { Copy, CopyPlus, Redo2, Trash2, Undo2, ZoomIn, ZoomOut } from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent as RPointer } from 'react'
import { clamp, freeSpot, KIND, personColor, resize, snap, type Box } from '@/lib/agreements/fields'
import type { Field, FieldKind } from '@/lib/agreements/types'
import { cn } from '@/lib/format'
import { Icon } from '@/components/icon'
import { ErrorState, IconButton, Skeleton } from '@/components/ui'
import { PdfPages, usePdf, useWidth } from './pdf-pages'

export type Person = { id: string; name: string }
const boxOf = (f: Field): Box => ({ x: f.x ?? 0, y: f.y ?? 0, w: f.w ?? 0.2, h: f.h ?? 0.03 })
const SNAP_PX = 6, TYPE = 'application/x-keystead-field'
/** Moves and copies fields with an undo history. The caller owns the list and saves it. */
export function usePlacer(fields: Field[], change: (f: Field[]) => void) {
  const past = useRef<Field[][]>([]), future = useRef<Field[][]>([]), now = useRef(fields), [, tick] = useState(0); now.current = fields
  const put = useCallback((next: Field[], keep = true) => { if (keep) { past.current = [...past.current.slice(-49), now.current]; future.current = [] } now.current = next; change(next); tick((n) => n + 1) }, [change])
  const step = (from: typeof past, to: typeof past) => { const x = from.current.pop(); if (x) { to.current.push(now.current); now.current = x; change(x); tick((n) => n + 1) } }
  return { put, now, undo: () => step(past, future), redo: () => step(future, past), canUndo: past.current.length > 0, canRedo: future.current.length > 0 }
}
export function PdfPlacer({ src, fields, people, editable, selected, onSelect, onChange, placing, ownerKey = 'recipient_id', activePerson }: { src: string; fields: Field[]; people: Person[]; editable: boolean; selected: string[]; onSelect: (ids: string[]) => void; onChange: (f: Field[]) => void; /** Set by the parent when a kind is chosen in the palette without pointing. */ placing: { kind: FieldKind; n: number } | null; ownerKey?: 'recipient_id' | 'role_key'; activePerson: string | null }) {
  const pdf = usePdf(src), scroll = useRef<HTMLDivElement>(null), room = useWidth(scroll), [zoom, setZoom] = useState(1), [page, setPage] = useState(1), [guides, setGuides] = useState<{ page: number; x: number | null; y: number | null } | null>(null), clip = useRef<Field[]>([]), [said, say] = useState('')
  const h = usePlacer(fields, onChange), width = Math.round(Math.min(860, Math.max(240, room - 32)) * zoom), pick = useMemo(() => fields.filter((f) => selected.includes(f.id)), [fields, selected])
  const owner = (f: Field) => f[ownerKey] ?? null, add = useCallback((kind: FieldKind, pg: number, at?: { x: number; y: number }) => {
    const s = pdf.sizes?.[pg - 1]; if (!s) return; const [pw, ph] = KIND[kind].size, w = Math.min(0.9, pw / s.w), hh = Math.min(0.5, ph / s.h), raw = clamp({ w, h: hh, x: (at?.x ?? 0.3) - (at ? w / 2 : 0), y: (at?.y ?? 0.35) - (at ? hh / 2 : 0) })
    const b = at ? raw : freeSpot(raw, h.now.current.filter((f) => f.page === pg).map(boxOf)), f: Field = { id: uuid(), recipient_id: null, [ownerKey]: activePerson, kind, label: KIND[kind].label, required: kind !== 'checkbox', options: ['radio', 'select', 'multi_select'].includes(kind) ? ['Option 1', 'Option 2'] : null, default_value: kind === 'date' ? 'today' : null, page: pg, ...b, position: h.now.current.length }
    h.put([...h.now.current, f]); onSelect([f.id]); say(`${f.label} added to page ${pg}`); requestAnimationFrame(() => document.getElementById(`pf-${f.id}`)?.focus({ preventScroll: !!at }))
  }, [pdf.sizes, activePerson, ownerKey]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (placing) add(placing.kind, page) }, [placing]) // eslint-disable-line react-hooks/exhaustive-deps
  const edit = (ids: string[], f: (b: Box, x: Field) => Box, keep = true) => h.put(h.now.current.map((x) => (ids.includes(x.id) ? { ...x, ...f(boxOf(x), x) } : x)), keep)
  const remove = () => { h.put(fields.filter((f) => !selected.includes(f.id))); onSelect([]); say(`${pick.length} removed`) }
  const paste = (from: Field[], pg?: number) => { const made = from.map((f) => ({ ...f, id: uuid(), page: pg ?? f.page, value: undefined, ...clamp({ ...boxOf(f), x: (f.x ?? 0) + (pg && pg !== f.page ? 0 : 0.02), y: (f.y ?? 0) + (pg && pg !== f.page ? 0 : 0.02) }) })); if (made.length) { h.put([...h.now.current, ...made]); onSelect(made.map((m) => m.id)); say(`${made.length} copied`) } }
  const everywhere = () => { const of = pdf.sizes!.length, made = pick.flatMap((f) => Array.from({ length: of }, (_, i) => i + 1).filter((p) => p !== f.page && !fields.some((o) => o.page === p && o.kind === f.kind && owner(o) === owner(f) && Math.abs((o.x ?? 0) - (f.x ?? 0)) < 0.01 && Math.abs((o.y ?? 0) - (f.y ?? 0)) < 0.01)).map((p) => ({ ...f, id: uuid(), page: p, value: undefined }))); h.put([...fields, ...made]); say(made.length ? `Copied to ${of - 1} more pages` : 'Already on every page') }
  const keys = (e: KeyboardEvent) => {
    if (!editable || (e.target as HTMLElement).closest('input,textarea,select,[contenteditable=true]')) return; const mod = e.metaKey || e.ctrlKey, k = e.key.toLowerCase(), eat = () => { e.preventDefault(); e.stopPropagation() }
    if (mod && k === 'z') { eat(); if (e.shiftKey) h.redo(); else h.undo(); return } if (mod && k === 'v' && clip.current.length) { eat(); return paste(clip.current, page) } if (mod && k === 'a') { eat(); return onSelect(fields.filter((f) => f.page === page).map((f) => f.id)) }
    if (!pick.length) return; if (e.key === 'Escape') { eat(); return onSelect([]) } if (e.key === 'Delete' || e.key === 'Backspace') { eat(); return remove() } if (mod && k === 'c') { clip.current = pick; say(`${pick.length} copied`); return } if (mod && k === 'd') { eat(); return paste(pick) }
    const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key]; if (!d) return; eat(); const by = e.shiftKey ? 10 : 1
    edit(selected, (b, f) => { const s = pdf.sizes![(f.page ?? 1) - 1]!, dx = (d[0]! * by) / s.w, dy = (d[1]! * by) / s.h; return e.altKey ? resize(b, dx, dy) : clamp({ ...b, x: b.x + dx, y: b.y + dy }) })
  }
  const start = (e: RPointer, f: Field, mode: 'move' | 'size') => {
    if (e.button !== 0) return; e.stopPropagation(); const ids = e.shiftKey ? (selected.includes(f.id) ? selected.filter((x) => x !== f.id) : [...selected, f.id]) : selected.includes(f.id) ? selected : [f.id]; onSelect(ids); if (!editable || !ids.includes(f.id)) return
    const el = (e.currentTarget as HTMLElement).closest<HTMLElement>('[data-page]')!, r = el.getBoundingClientRect(), x0 = e.clientX, y0 = e.clientY, from = new Map(h.now.current.filter((x) => ids.includes(x.id)).map((x) => [x.id, boxOf(x)])), rest = h.now.current.filter((x) => x.page === f.page && !ids.includes(x.id)).map(boxOf); let first = true
    const move = (ev: PointerEvent) => {
      const dx = (ev.clientX - x0) / r.width, dy = (ev.clientY - y0) / r.height; if (first && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 3) return; const keep = first; first = false; const lead = from.get(f.id)!
      if (mode === 'size') { edit([f.id], () => resize(lead, dx, dy), keep); return }
      const s = ev.altKey ? { box: clamp({ ...lead, x: lead.x + dx, y: lead.y + dy }), gx: null, gy: null } : snap({ ...lead, x: lead.x + dx, y: lead.y + dy }, rest, SNAP_PX / r.width, SNAP_PX / r.height), mx = s.box.x - lead.x, my = s.box.y - lead.y
      setGuides({ page: f.page ?? 1, x: s.gx, y: s.gy }); edit(ids, (_, x) => { const b = from.get(x.id)!; return clamp({ ...b, x: b.x + mx, y: b.y + my }) }, keep)
    }
    const up = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', up); removeEventListener('pointercancel', up); setGuides(null) }; addEventListener('pointermove', move); addEventListener('pointerup', up); addEventListener('pointercancel', up)
  }
  const go = (n: number) => scroll.current?.querySelector(`[data-page="${n}"]`)?.scrollIntoView({ block: 'start', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' })
  useEffect(() => { const el = selected.length === 1 && document.getElementById(`pf-${selected[0]}`); if (el && !el.contains(document.activeElement)) el.scrollIntoView({ block: 'nearest' }) }, [selected])
  if (pdf.error) return <div className="grid h-full place-items-center"><ErrorState error={pdf.error} retry={pdf.retry} /></div>
  const of = pdf.sizes?.length ?? 0
  return <div className="flex h-full min-h-0 flex-col" onKeyDown={keys}>
    <div role="toolbar" aria-label="Pages and fields" className="flex flex-wrap items-center gap-1 border-b border-line bg-surface px-3 py-1.5 text-sm"><label className="flex items-center gap-1.5 text-ink-2">Page <select data-action="agreements.pdf-placer.go-to-page" aria-label="Go to page" className="h-7 rounded border border-line-strong bg-surface px-1" value={page} onChange={(e) => go(Number(e.target.value))}>{Array.from({ length: of }, (_, i) => <option key={i} value={i + 1}>{i + 1}</option>)}</select> of {of || '…'}</label><span className="mx-1 h-5 w-px bg-line" />
      <IconButton data-action="agreements.pdf-placer.zoom-out" label="Zoom out" icon={ZoomOut} disabled={zoom <= 0.5} onClick={() => setZoom((z) => Math.max(0.5, z - 0.25))} /><span className="w-10 text-center text-xs text-ink-2">{Math.round(zoom * 100)}%</span><IconButton data-action="agreements.pdf-placer.zoom-in" label="Zoom in" icon={ZoomIn} disabled={zoom >= 3} onClick={() => setZoom((z) => Math.min(3, z + 0.25))} />
      {editable && <><span className="mx-1 h-5 w-px bg-line" /><IconButton data-action="agreements.pdf-placer.undo" label="Undo" icon={Undo2} disabled={!h.canUndo} onClick={h.undo} /><IconButton data-action="agreements.pdf-placer.redo" label="Redo" icon={Redo2} disabled={!h.canRedo} onClick={h.redo} /><IconButton data-action="agreements.pdf-placer.duplicate" label="Duplicate" icon={Copy} disabled={!pick.length} onClick={() => paste(pick)} />{of > 1 && <IconButton data-action="agreements.pdf-placer.copy-to-all-pages" label="Copy to all pages" icon={CopyPlus} disabled={!pick.length} onClick={everywhere} />}<IconButton data-action="agreements.pdf-placer.remove" label="Remove" icon={Trash2} disabled={!pick.length} onClick={remove} /></>}<span role="status" className="sr-only">{said}</span></div>
    <div ref={scroll} className="min-h-0 flex-1 overflow-auto bg-sunken py-4" onPointerDown={() => onSelect([])}>
      {!pdf.doc ? <Skeleton className="mx-auto aspect-[1/1.41] w-[min(860px,calc(100%-32px))]" /> : <PdfPages doc={pdf.doc} sizes={pdf.sizes!} width={width} onSeen={(n, on) => on && setPage(n)} overlay={(n) => <Layer page={n} editable={editable} onDrop={(k, at) => add(k, n, at)}>
        {guides?.page === n && guides.x !== null && <span aria-hidden className="absolute inset-y-0 w-px bg-signal" style={{ left: `${guides.x * 100}%` }} />}{guides?.page === n && guides.y !== null && <span aria-hidden className="absolute inset-x-0 h-px bg-signal" style={{ top: `${guides.y * 100}%` }} />}
        {fields.filter((f) => f.page === n).map((f) => { const on = selected.includes(f.id), c = personColor(owner(f), people), who = people.find((p) => p.id === owner(f))?.name ?? 'nobody yet', b = boxOf(f); return <div data-action="agreements.pdf-placer.open-label" key={f.id} data-item={f.id} id={`pf-${f.id}`} tabIndex={0} role="button" aria-pressed={on} aria-label={`${f.label}, ${who}${f.required ? ', required' : ''}`} aria-describedby={editable ? 'pf-help' : undefined} onFocus={() => !on && onSelect([f.id])} onPointerDown={(e) => start(e, f, 'move')} className={cn('absolute flex touch-none items-center gap-1 rounded-[3px] border px-1 text-[11px] leading-none text-black select-none', editable && 'cursor-move', on && 'z-10 outline-2 outline-offset-1')} style={{ left: `${b.x * 100}%`, top: `${b.y * 100}%`, width: `${b.w * 100}%`, height: `${b.h * 100}%`, borderColor: c, outlineColor: c, background: `color-mix(in srgb, ${c} 18%, #ffffffcc)` } as CSSProperties}><Icon name={KIND[f.kind]?.icon} className="size-3 shrink-0" /><span className="truncate">{f.label}{f.required && ' *'}</span>{on && editable && selected.length === 1 && <span aria-hidden onPointerDown={(e) => start(e, f, 'size')} className="absolute -right-1.5 -bottom-1.5 size-3.5 cursor-nwse-resize touch-none rounded-full border-2 border-white" style={{ background: c }} />}</div> })}</Layer>} />}
      <p id="pf-help" className="sr-only">Arrow keys move it, with Shift by ten. Alt and arrow keys change its size. Delete removes it.</p></div></div>
}
function Layer({ page, editable, onDrop, children }: { page: number; editable: boolean; onDrop: (k: FieldKind, at: { x: number; y: number }) => void; children: React.ReactNode }) {
  return <div data-layer={page} className="absolute inset-0" onDragOver={(e) => { if (editable && e.dataTransfer.types.includes(TYPE)) { e.preventDefault(); e.dataTransfer.dropEffect = 'copy' } }} onDrop={(e) => { const k = e.dataTransfer.getData(TYPE) as FieldKind; if (!editable || !(k in KIND)) return; e.preventDefault(); const r = e.currentTarget.getBoundingClientRect(); onDrop(k, { x: (e.clientX - r.left) / r.width, y: (e.clientY - r.top) / r.height }) }}>{children}</div>
}
export const dragField = (e: React.DragEvent, k: FieldKind) => { e.dataTransfer.setData(TYPE, k); e.dataTransfer.effectAllowed = 'copy' }
