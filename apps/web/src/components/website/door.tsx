'use client'
/** The first view: the arch puts itself together, its keystone last, and scrolling leads through its door into the product. */
import { useEffect, useRef, type CSSProperties } from 'react'
const STONES = ['Contacts', 'Deals', 'Quotes', 'Projects', '', 'Tasks', 'Time', 'Invoices', 'Reports']
const N = STONES.length, R = 300, r = 196, CX = 320, CY = 320, FOOT = 640, GAP = 0.011
const at = (rad: number, a: number) => [CX - Math.cos(a) * rad, CY - Math.sin(a) * rad] as const, pt = (rad: number, a: number) => at(rad, a).map((n) => n.toFixed(2)).join(',')
/** The opening, as a hole in a black wall much larger than any screen. */
const WALL = `M-9000 -9000H9640V9640H-9000Z M${CX - r} ${FOOT}V${CY}A${r} ${r} 0 0 1 ${CX + r} ${CY}V${FOOT}Z`
const clamp = (n: number) => Math.min(1, Math.max(0, n)), ease = (t: number) => t * t * (3 - 2 * t)

export function Door({ headline, lead, picture, actions }: { headline: string; lead: string; picture: string; actions: React.ReactNode }) {
  const root = useRef<HTMLElement>(null), arch = useRef<SVGSVGElement>(null), shot = useRef<HTMLDivElement>(null), words = useRef<HTMLDivElement>(null), place = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const el = root.current!, a = arch.current!, s = shot.current!, w = words.current!, p = place.current!, still = matchMedia('(prefers-reduced-motion: reduce)'); let frame = 0
    const draw = () => {
      frame = 0; const stage = el.firstElementChild!.getBoundingClientRect(), box = p.getBoundingClientRect(), k = box.width / 640
      const t = still.matches ? 0 : clamp(-el.getBoundingClientRect().top / Math.max(1, el.offsetHeight - innerHeight)), go = ease(clamp(t / 0.8)), W = stage.width, H = stage.height
      // The middle of the opening, where it stands and where it goes.
      const doorW = 2 * r * k, doorH = (FOOT - CY + r) * k, x0 = box.left - stage.left + CX * k, y0 = box.top - stage.top + (FOOT + CY - r) / 2 * k, x = x0 + (W / 2 - x0) * go, y = y0 + (H / 2 + 24 - y0) * go
      // Large enough at the end that no stone is left on the screen.
      const full = Math.max(W / doorW, H / doorH) * 2.3, scale = k * Math.exp(Math.log(full) * go)
      a.style.transform = `translate(${x}px,${y}px) scale(${scale}) translate(${-CX}px,${-(FOOT + CY - r) / 2}px)`; a.style.visibility = go >= 1 ? 'hidden' : ''
      const sw = s.offsetWidth, sh = s.offsetHeight, s0 = Math.max(doorW / sw, doorH / sh) * 1.02; s.style.transform = `translate(${x - sw / 2}px,${y - sh / 2}px) scale(${s0 + (1 - s0) * go})`; s.style.borderRadius = `${12 * go}px`
      w.style.opacity = String(1 - clamp(t / 0.28)); w.style.transform = `translateY(${-60 * clamp(t / 0.28)}px)`; w.style.visibility = t > 0.3 ? 'hidden' : ''
      document.documentElement.toggleAttribute('data-out', t > 0.34)
    }
    const ask = () => { frame ||= requestAnimationFrame(draw) }
    draw(); el.dataset.ready = ''; addEventListener('scroll', ask, { passive: true }); addEventListener('resize', ask); still.addEventListener('change', ask); const o = new ResizeObserver(ask); o.observe(p)
    return () => { cancelAnimationFrame(frame); removeEventListener('scroll', ask); removeEventListener('resize', ask); still.removeEventListener('change', ask); o.disconnect(); document.documentElement.removeAttribute('data-out') }
  }, [])
  const stone = (i: number, dx: number, dy: number, turn = 0) => ({ '--i': i, '--dx': `${dx}px`, '--dy': `${dy}px`, '--turn': `${turn}deg` }) as CSSProperties
  return <section ref={root} className="ws-door">
    <div className="ws-stage">
      <div ref={shot} className="ws-shot"><img src={picture} alt="A dashboard in Keystead with hours, pipeline and tasks" width={2000} height={1250} fetchPriority="high" /></div>
      <svg ref={arch} width={640} height={660} viewBox="0 0 640 660" className="ws-arch" role="img" aria-label="An arch built of the parts of a business, held by its keystone">
        <path d={WALL} fillRule="evenodd" fill="#000" /><path d={`M${CX - r} ${FOOT}V${CY}A${r} ${r} 0 0 1 ${CX + r} ${CY}V${FOOT}Z`} className="ws-dark" fill="#000" />
        {[0, 1, 2].flatMap((row) => [CX - R, CX + r].map((x, side) => <rect key={`${row}${side}`} className="ws-stone" style={stone(2 - row, side ? 160 : -160, 0)} x={x + 1.5} y={CY + 5 + row * 106} width={R - r - 3} height={102} rx={2} />))}
        {STONES.map((s, i) => { const a = (Math.PI * i) / N + GAP, b = (Math.PI * (i + 1)) / N - GAP, m = (a + b) / 2, key = !s, up = key ? 26 : 0, [tx, ty] = at((R + r) / 2, m), out = i < 4 ? i : 8 - i
          return <g key={i} className={key ? 'ws-key' : 'ws-stone'} style={key ? undefined : stone(3 + out, -Math.cos(m) * 190, -Math.sin(m) * 190, (i < 4 ? -1 : 1) * 14)}>
            <path d={`M${pt(r - up / 2, a)} L${pt(R + up, a)} A${R + up} ${R + up} 0 0 1 ${pt(R + up, b)} L${pt(r - up / 2, b)} A${r} ${r} 0 0 0 ${pt(r - up / 2, a)}Z`} />
            {s && <text x={tx} y={ty} transform={`rotate(${(m * 180) / Math.PI - 90 + (i < 2 ? 90 : i > 6 ? -90 : 0)} ${tx} ${ty})`} textAnchor="middle" dominantBaseline="central">{s}</text>}</g> })}
        <path d={`M-9000 ${FOOT}H9640`} stroke="#ffffff3d" vectorEffect="non-scaling-stroke" />
      </svg>
      <div className="ws-front"><div ref={words} className="ws-words"><h1>{headline}</h1><p>{lead}</p>{actions}</div><div ref={place} className="ws-place" aria-hidden /></div>
    </div>
  </section>
}
