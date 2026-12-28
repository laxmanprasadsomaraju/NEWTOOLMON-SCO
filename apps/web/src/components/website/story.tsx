'use client'
/** One job from the first call to the payment. The figure at the bottom never moves: that it is the same one is the point. */
import { useEffect, useRef, useState } from 'react'
import { cn } from '@/lib/format'
import type { Scene, Website } from '@/lib/website'
const LINES = [['Discovery and wireframes', '24 h', '2,880.00'], ['Visual design', '40 h', '4,800.00'], ['Website build', '70 h', '9,100.00'], ['Launch training', '1', '600.00']] as const
const HEAD: Record<Scene, [string, string]> = { deal: ['Deal', 'Won'], quote: ['Quote Q-2026-0001', 'Accepted'], project: ['Project', 'On track'], hours: ['Hours', '134:00 of 134:00'], invoice: ['Invoice INV-2026-0001', 'Paid'] }
const FOOT: Record<Scene, string> = { deal: 'Value of the deal', quote: 'Total of the quote', project: 'Budget of the project', hours: 'Worked, and still within', invoice: 'Received' }
const BARS = [['Discovery', 0, 24, '#1c62c4'], ['Design', 18, 34, '#8a4fd0'], ['Build', 42, 44, '#18794e'], ['Launch', 84, 14, '#b7791f']] as const
const WEEKS = [['Kai', [22, 24, 18]], ['Priya', [16, 20, 14]], ['Ada', [6, 8, 6]]] as const
function Inside({ scene }: { scene: Scene }) {
  if (scene === 'deal') return <div className="ws-lanes">{['Lead', 'Proposal', 'Won'].map((l) => <div key={l}><span>{l}</span></div>)}<div className="ws-deal"><b>Harbour website</b><span>Harbour Coffee</span></div></div>
  if (scene === 'project') return <div className="ws-bars">{BARS.map(([n, from, len, c], i) => <div key={n} style={{ '--i': i } as React.CSSProperties}><span>{n}</span><i><b style={{ left: `${from}%`, width: `${len}%`, background: c }} /></i></div>)}</div>
  if (scene === 'hours') return <table className="ws-hours"><thead><tr><th /><th>Week 1</th><th>Week 2</th><th>Week 3</th></tr></thead><tbody>{WEEKS.map(([n, h], y) => <tr key={n}><th>{n}</th>{h.map((v, x) => <td key={x} style={{ '--i': y + x * 3, '--fill': `${(v / 24) * 100}%` } as React.CSSProperties}><span>{v} h</span></td>)}</tr>)}</tbody></table>
  return <ul className="ws-lines">{LINES.map(([n, q, a], i) => <li key={n} style={{ '--i': i } as React.CSSProperties}><span>{n}</span><span>{q}</span><span>€{a}</span></li>)}{scene === 'quote' ? <li className="ws-yes" style={{ '--i': 5 } as React.CSSProperties}>Accepted by Mina Okafor</li> : <li className="ws-yes" style={{ '--i': 5 } as React.CSSProperties}>Matched to the bank statement</li>}</ul>
}
export function Sheet({ scene }: { scene: Scene }) {
  return <div className="ws-sheet"><header><div><b>{HEAD[scene][0]}</b><span>Harbour website for Harbour Coffee</span></div><em key={scene}>{HEAD[scene][1]}</em></header><div key={scene} className="ws-inside"><Inside scene={scene} /></div><footer><span key={scene}>{FOOT[scene]}</span><strong>€17,380.00</strong></footer></div>
}
export function Story({ w }: { w: Website }) {
  const [now, setNow] = useState(0), list = useRef<HTMLOListElement>(null)
  useEffect(() => { const o = new IntersectionObserver((l) => { for (const e of l) if (e.isIntersecting) setNow(Number((e.target as HTMLElement).dataset.n)) }, { rootMargin: '-45% 0px -45% 0px' }); for (const c of list.current!.children) o.observe(c); return () => o.disconnect() }, [])
  const scene = w.steps[Math.min(now, w.steps.length - 1)]!.scene
  return <section id="how" className="ws-wrap ws-story"><div className="ws-intro"><h2>{w.storyTitle}</h2><p>{w.storyText}</p></div>
    <div className="ws-two"><ol ref={list}>{w.steps.map((s, i) => <li key={i} data-n={i} className={cn(i === now && 'ws-now')}><h3>{s.title}</h3><p>{s.text}</p><div className="ws-small"><Sheet scene={s.scene} /></div></li>)}</ol><div className="ws-large" aria-hidden><Sheet scene={scene} /></div></div></section>
}
