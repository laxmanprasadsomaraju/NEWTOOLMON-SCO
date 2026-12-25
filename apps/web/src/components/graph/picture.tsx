'use client'
import { Maximize, Minus, Plus } from 'lucide-react'
import { memo, useCallback, useEffect, useId, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent, type Ref } from 'react'
import { bounds, type Pos } from '@/lib/graph'
import { edgeId, place, towards, type XEdge, type XGraph, type XNode } from '@/lib/explore'
import { Icon } from '@/components/icon'
import { IconButton } from '@/components/ui'
import type { KindOf } from './kinds'
type Box = { x: number; y: number; w: number; h: number }
type Do = { down: (id: string, e: PointerEvent) => void; open: (id: string) => void; over: (id: string | null) => void }
const R = 18, BIG = 24
/** Kinds whose names stay readable however far out one zooms. */
const HUBS = new Set(['company', 'project'])
const short = (s: string, n = 17) => (s.length > n ? `${s.slice(0, n - 1).trimEnd()}…` : s)

/** One record. Drawn again only when something about it changes, which is what keeps hundreds of them quick. */
const Dot = memo(function Dot({ n, x, y, color, icon, kind, open, main, on, dim, more, first, act }: { n: XNode; x: number; y: number; color: string; icon: string; kind: string; open: boolean; main: boolean; on: boolean; dim: boolean; more: number; first: boolean; act: Do }) {
  const r = main ? BIG : R, i = main ? 22 : 17, name = n.title || kind, hub = main || HUBS.has(n.type), size = main ? 13 : hub ? 12.5 : 11.5
  return <g data-action="graph.picture.record" data-item={n.id} data-value={n.type} role="button" tabIndex={first ? 0 : -1} aria-pressed={on} aria-label={`${name}, ${kind}${n.detail ? `, ${n.detail}` : ''}${more ? `, ${more} more not shown` : ''}`} transform={`translate(${x} ${y})`} opacity={dim ? 0.25 : 1} className="group cursor-pointer outline-none" onPointerDown={(e) => act.down(n.id, e)} onPointerEnter={(e) => e.pointerType === 'mouse' && act.over(n.id)} onPointerLeave={() => act.over(null)} onDoubleClick={() => act.open(n.id)}>
    <circle r={r + 5} fill="none" stroke="var(--accent)" strokeWidth="2" className={on ? '' : 'opacity-0 group-focus-visible:opacity-100'} />
    <circle r={r} fill={open ? color : 'var(--surface)'} stroke={color} strokeWidth="1.75" /><use href={icon} x={-i / 2} y={-i / 2} width={i} height={i} color={open ? '#fff' : color} />
    {more > 0 && <g transform={`translate(${r - 3} ${-r + 1})`}><rect x="-3" y="-8" width={more > 99 ? 32 : more > 9 ? 25 : 19} height="15" rx="7.5" fill="var(--surface)" stroke="var(--line-strong)" /><text x={more > 99 ? 13 : more > 9 ? 9.5 : 6.5} y="3" textAnchor="middle" fontSize="9.5" fontWeight="600" fill="var(--ink-2)">+{more > 999 ? '999' : more}</text></g>}
    <text y={r + 15} textAnchor="middle" style={hub ? { fontSize: `calc(${size}px * var(--far, 1))`, transform: 'translateY(calc((var(--far, 1) - 1) * 10px))' } : { fontSize: size }} fontWeight={hub || on ? 650 : 500} fill="var(--ink)" stroke="var(--sunken)" strokeWidth="3.5" strokeLinejoin="round" paintOrder="stroke" data-label={hub || on ? 'always' : ''}>{short(name, main ? 26 : hub ? 20 : 17)}</text><title>{`${name}\n${kind}${n.detail ? ` · ${n.detail}` : ''}`}</title>
  </g>
})

export type PictureHandle = { focus: (id: string) => void }
/** The picture: records as marks, connections as lines. Moving and zooming never redraws the records. */
export function Picture({ g, centre, opened, selected, trail, kinds, label, onSelect, onOpen, ref }: { g: XGraph; centre: string | null; opened: Set<string>; selected: string | null; trail?: XEdge[]; kinds: KindOf; label: string; onSelect: (id: string | null) => void; onOpen: (id: string) => void; ref?: Ref<PictureHandle> }) {
  const uid = useId().replace(/[^\w-]/g, ''), svg = useRef<SVGSVGElement>(null), box = useRef<Box>({ x: -400, y: -260, w: 800, h: 520 }), keep = useRef<Record<string, Pos>>({}), [moved, setMoved] = useState<Record<string, Pos>>({}), [hover, setHover] = useState<string | null>(null), sig = g.nodes.map((n) => n.id).join('|'), root = useRef(centre)
  if (root.current !== centre) { root.current = centre; keep.current = {} }
  const pos = useMemo(() => place(g.nodes, g.edges, centre, Object.fromEntries(g.nodes.flatMap((n) => (keep.current[n.id] ? [[n.id, keep.current[n.id]!]] : [])))), [sig, centre]) // eslint-disable-line react-hooks/exhaustive-deps -- placed again only when the set of records changes
  const at = useMemo(() => ({ ...pos, ...Object.fromEntries(Object.entries(moved).filter(([k]) => pos[k])) }), [pos, moved]); useEffect(() => { keep.current = { ...keep.current, ...at } }, [at])
  // How large names are drawn follows the zoom once it settles: sizing hundreds of them at every step would make zooming stutter.
  const settle = useRef<ReturnType<typeof setTimeout>>(undefined), names = useCallback(() => { const e = svg.current; if (!e) return; const k = box.current.w / (e.clientWidth || 1), far = String(Math.max(1, Math.min(4, Math.round(k * 4) / 4))); e.toggleAttribute('data-far', k > 1.7); if (e.style.getPropertyValue('--far') !== far) e.style.setProperty('--far', far) }, []); useEffect(() => () => clearTimeout(settle.current), [])
  const show = useCallback((b: Box) => { box.current = b; const e = svg.current; if (!e) return; e.setAttribute('viewBox', `${b.x} ${b.y} ${b.w} ${b.h}`); clearTimeout(settle.current); if (e.style.getPropertyValue('--far')) settle.current = setTimeout(names, 120); else names() }, [names])
  const fit = useCallback(() => { const e = svg.current; if (!e) return; const b = bounds(Object.values(at), 70), r = (e.clientWidth || 1) / (e.clientHeight || 1), w = Math.max(b.w, b.h * r, (e.clientWidth || 600) * 0.8), h = w / r; show({ x: b.x - (w - b.w) / 2, y: b.y - (h - b.h) / 2, w, h }) }, [at, show])
  const fitted = useRef(fit); fitted.current = fit; useLayoutEffect(() => { fitted.current() }, [sig])
  useLayoutEffect(() => { const e = svg.current!; let w = e.clientWidth; const o = new ResizeObserver(() => { if (Math.abs(e.clientWidth - w) < 2) return; w = e.clientWidth; fitted.current() }); o.observe(e); return () => o.disconnect() }, [])
  const zoom = useCallback((k: number, cx?: number, cy?: number) => { const b = box.current, w = Math.max(220, Math.min(16000, b.w * k)), f = w / b.w, x = cx ?? b.x + b.w / 2, y = cy ?? b.y + b.h / 2; show({ x: x - (x - b.x) * f, y: y - (y - b.y) * f, w, h: b.h * f }) }, [show])
  useEffect(() => { const e = svg.current!, f = (ev: WheelEvent) => { ev.preventDefault(); const b = box.current, r = e.getBoundingClientRect(), k = b.w / r.width; if (ev.ctrlKey || ev.metaKey || (Math.abs(ev.deltaY) >= 50 && !ev.deltaX)) zoom(ev.deltaY > 0 ? 1.12 : 0.89, b.x + (ev.clientX - r.left) * k, b.y + (ev.clientY - r.top) * k); else show({ ...b, x: b.x + ev.deltaX * k, y: b.y + ev.deltaY * k }) }; e.addEventListener('wheel', f, { passive: false }); return () => e.removeEventListener('wheel', f) }, [show, zoom])
  /** Brings a record into view and gives it the keyboard. */
  const focus = useCallback((id: string) => { const p = at[id], b = box.current; if (p && (p.x < b.x + 40 || p.x > b.x + b.w - 40 || p.y < b.y + 40 || p.y > b.y + b.h - 40)) show({ ...b, x: p.x - b.w / 2, y: p.y - b.h / 2 }); svg.current?.querySelector<SVGGElement>(`[data-item="${id}"]`)?.focus() }, [at, show])
  useImperativeHandle(ref, () => ({ focus }), [focus])

  const live = useRef({ at, onSelect, onOpen }); live.current = { at, onSelect, onOpen }
  const touches = useRef(new Map<number, { x: number; y: number }>())
  const down = useCallback((id: string | null, e: PointerEvent) => {
    if (e.button !== 0) return; e.stopPropagation(); const el = svg.current!, all = touches.current; all.set(e.pointerId, { x: e.clientX, y: e.clientY }); const k = box.current.w / (el.clientWidth || 1), x0 = e.clientX, y0 = e.clientY, b0 = box.current, p0 = id ? live.current.at[id] : null, mine = e.pointerId; let far = false, last = 0
    el.setPointerCapture(mine)
    const move = (ev: globalThis.PointerEvent) => {
      if (ev.pointerId !== mine) return; const was = all.get(mine)!, others = [...all].filter(([i]) => i !== mine)
      if (others.length) { const o = others[0]![1], d0 = Math.hypot(was.x - o.x, was.y - o.y), d1 = Math.hypot(ev.clientX - o.x, ev.clientY - o.y), r = el.getBoundingClientRect(), b = box.current, s = b.w / r.width; all.set(mine, { x: ev.clientX, y: ev.clientY }); far = true; if (d0 > 8 && d1 > 8) zoom(d0 / d1, b.x + ((o.x + ev.clientX) / 2 - r.left) * s, b.y + ((o.y + ev.clientY) / 2 - r.top) * s); return }
      all.set(mine, { x: ev.clientX, y: ev.clientY }); if (!far && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5) return; far = true; const dx = (ev.clientX - x0) * k, dy = (ev.clientY - y0) * k
      if (id && p0) { cancelAnimationFrame(last); last = requestAnimationFrame(() => setMoved((m) => ({ ...m, [id]: { x: p0.x + dx, y: p0.y + dy } }))) } else show({ ...b0, x: b0.x - dx, y: b0.y - dy })
    }
    const up = (ev: globalThis.PointerEvent) => { if (ev.pointerId !== mine) return; all.delete(mine); el.removeEventListener('pointermove', move); el.removeEventListener('pointerup', up); el.removeEventListener('pointercancel', up); if (!far && ev.type === 'pointerup') live.current.onSelect(id) }
    el.addEventListener('pointermove', move); el.addEventListener('pointerup', up); el.addEventListener('pointercancel', up)
  }, [show, zoom])
  const act = useMemo<Do>(() => ({ down, open: (id) => live.current.onOpen(id), over: setHover }), [down])
  const keys = (e: KeyboardEvent) => {
    const d = ({ ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] } as Record<string, [number, number]>)[e.key], id = (e.target as Element).closest?.('[data-item]')?.getAttribute('data-item') ?? null, b = box.current
    if (d) { e.preventDefault(); if (e.shiftKey || !id) return show({ ...b, x: b.x + d[0] * b.w * 0.1, y: b.y + d[1] * b.w * 0.1 }); const to = towards(at, id, d[0], d[1]); if (to) { onSelect(to); focus(to) } }
    else if (id && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); if (selected === id) onOpen(id); else onSelect(id) } else if (e.key === '+' || e.key === '=') zoom(0.8); else if (e.key === '-') zoom(1.25); else if (e.key === '0') fit(); else if (e.key === 'Escape' && selected) { e.stopPropagation(); onSelect(null) }
  }

  const trailIds = useMemo(() => (trail?.length ? new Set(trail.flatMap((e) => [e.from, e.to])) : null), [trail]), near = hover ?? (trailIds || selected === centre ? null : selected)
  const linked = useMemo(() => { if (!near) return trailIds; const s = new Set([near]); for (const e of g.edges) { if (e.from === near) s.add(e.to); else if (e.to === near) s.add(e.from) } return s }, [near, trailIds, g.edges])
  // All quiet lines are one shape; only those of the record in question are drawn on their own, with a name.
  const [lines, loud] = useMemo(() => {
    const pairs = new Map<string, XEdge[]>(), step = new Set(trail?.map(edgeId)), loud: XEdge[][] = []; let d = ''
    for (const e of g.edges) if (e.from !== e.to) { const k = e.from < e.to ? `${e.from}|${e.to}` : `${e.to}|${e.from}`, l = pairs.get(k); if (l) l.push(e); else pairs.set(k, [e]) }
    for (const es of pairs.values()) { const a = at[es[0]!.from], b = at[es[0]!.to]; if (!a || !b) continue; if (near ? es[0]!.from === near || es[0]!.to === near : es.some((e) => step.has(edgeId(e)))) loud.push(es); else d += `M${a.x} ${a.y}L${b.x} ${b.y}` }
    return [d, loud] as const
  }, [g.edges, at, near, trail])
  const extra = useMemo(() => { const m = new Map<string, number>(); for (const x of g.more) m.set(x.id, (m.get(x.id) ?? 0) + x.count); return m }, [g.more]), types = useMemo(() => [...new Set(g.nodes.map((n) => n.type))], [g.nodes]), first = selected && at[selected] ? selected : centre && at[centre] ? centre : g.nodes[0]?.id
  return <div className="relative size-full overflow-hidden rounded-lg border border-line bg-sunken" onKeyDown={keys}>
    <svg ref={svg} role="group" aria-label={label} aria-describedby={`${uid}-how`} className="size-full cursor-grab touch-none select-none active:cursor-grabbing [&[data-far]_[data-label='']]:hidden" onPointerDown={(e) => down(null, e)}>
      <defs>{types.map((t) => <symbol key={t} id={`${uid}-${t}`} viewBox="0 0 24 24"><Icon name={kinds(t).icon} className="size-6" /></symbol>)}</defs>
      <path d={lines} fill="none" stroke="var(--line-strong)" strokeWidth="1.1" opacity={linked ? 0.35 : 1} />
      {loud.map((es) => { const e = es[0]!, a = at[e.from]!, b = at[e.to]!; return <line key={edgeId(e)} x1={a.x} y1={a.y} x2={b.x} y2={b.y} stroke="var(--accent)" strokeWidth="1.4" /> })}
      {g.nodes.map((n) => { const p = at[n.id]; if (!p) return null; const k = kinds(n.type); return <Dot key={n.id} n={n} x={p.x} y={p.y} color={k.color} icon={`#${uid}-${n.type}`} kind={k.name} open={opened.has(n.id)} main={n.id === centre} on={n.id === selected} dim={!!linked && !linked.has(n.id)} more={extra.get(n.id) ?? 0} first={n.id === first} act={act} /> })}
      {loud.length <= 8 && loud.map((es) => { const e = es[0]!, a = at[e.from]!, b = at[e.to]!, names = [...new Set(es.map((x) => x.name))]; return Math.hypot(a.x - b.x, a.y - b.y) > 70 && <text key={edgeId(e)} x={(a.x + b.x) / 2} y={(a.y + b.y) / 2 + 3} textAnchor="middle" fontSize="10.5" fill="var(--ink-2)" stroke="var(--sunken)" strokeWidth="4" strokeLinejoin="round" paintOrder="stroke" className="pointer-events-none">{short(names.join(', '), 26)}</text> })}
    </svg>
    <p id={`${uid}-how`} className="sr-only">Arrow keys go from record to record. Enter selects one, Enter again shows what it is connected to. Plus, minus and zero zoom. The List view has the same records as text.</p>
    <div className="absolute right-2 bottom-2 flex rounded-md border border-line bg-surface"><IconButton data-action="graph.picture.zoom-in" label="Zoom in" icon={Plus} onClick={() => zoom(0.8)} /><IconButton data-action="graph.picture.zoom-out" label="Zoom out" icon={Minus} onClick={() => zoom(1.25)} /><IconButton data-action="graph.picture.fit" label="Show everything" icon={Maximize} onClick={() => fit()} /></div>
  </div>
}
