'use client'
import { Check, Copy } from 'lucide-react'
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import type { Role } from '@/lib/website'
/** Comes in once, when it is reached. Without scripts, or with less motion, it is simply there. */
export function Rise({ children, className }: { children: ReactNode; className?: string }) {
  const el = useRef<HTMLDivElement>(null)
  useEffect(() => { const e = el.current!; if (e.getBoundingClientRect().top < innerHeight) return; e.dataset.wait = ''; const o = new IntersectionObserver(([x]) => { if (x?.isIntersecting) { delete e.dataset.wait; o.disconnect() } }, { rootMargin: '0px 0px -12% 0px' }); o.observe(e); return () => o.disconnect() }, [])
  return <div ref={el} className={`ws-rise ${className ?? ''}`}>{children}</div>
}
export function Roles({ roles }: { roles: Role[] }) {
  const [now, setNow] = useState(0), tabs = useRef<HTMLDivElement>(null), r = roles[Math.min(now, roles.length - 1)]!
  const keys = (e: KeyboardEvent) => { const d = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key]; if (!d) return; e.preventDefault(); const n = (now + d + roles.length) % roles.length; setNow(n); (tabs.current!.children[n] as HTMLElement).focus() }
  return <div className="ws-roles"><div ref={tabs} role="tablist" aria-label="Roles" onKeyDown={keys}>{roles.map((x, i) => <button key={x.name} data-item={x.name} type="button" role="tab" id={`role-${i}`} aria-controls="role-panel" aria-selected={i === now} tabIndex={i === now ? 0 : -1} data-action="website.parts.role" onClick={() => setNow(i)}>{x.name}</button>)}</div>
    <div role="tabpanel" id="role-panel" aria-labelledby={`role-${now}`} key={now}><div className="ws-view"><img src={r.picture ?? `/website/${r.screen}.webp`} alt={`What a ${r.name.toLowerCase()} sees`} width={2000} height={1250} loading="lazy" /></div><h3>{r.title}</h3><p>{r.text}</p></div></div>
}
/** A small working piece of the real thing: the agent waits until somebody says yes. */
export function Ask() {
  const [said, setSaid] = useState<'yes' | 'no' | null>(null)
  return <div className="ws-ask"><p className="ws-you">Which projects are over budget? Send the client of the worst one an update.</p>
    <div className="ws-agent"><p>Two are over. <b>Harbour website</b> is furthest, at 166% of its hours. The figure comes from 134 planned and 222.5 logged hours.</p>
      <div className="ws-card"><b>Send this message to Mina Okafor?</b><p>“The site is ready for review. We used more hours than planned, and I’d like to talk that through on Thursday.”</p>
        <div aria-live="polite">{said ? <p className="ws-said">{said === 'yes' ? 'Sent, and noted in the log under your name.' : 'Not sent. The draft stays with you.'} <button type="button" data-action="website.parts.again" onClick={() => setSaid(null)}>Ask me again</button></p> : <><button type="button" data-action="website.parts.yes" className="ws-main" onClick={() => setSaid('yes')}>Send message</button><button type="button" data-action="website.parts.no" onClick={() => setSaid('no')}>Don’t send</button></>}</div></div></div></div>
}
export function Commands({ lines }: { lines: string[] }) {
  const [done, setDone] = useState(-1)
  const copy = (l: string, i: number) => void navigator.clipboard?.writeText(l).then(() => { setDone(i); setTimeout(() => setDone(-1), 1600) }).catch(() => {})
  return <ol className="ws-commands">{lines.map((l, i) => <li key={i}><code>{l}</code><button type="button" data-action="website.parts.copy" aria-label={done === i ? 'Copied' : `Copy command ${i + 1}`} onClick={() => copy(l, i)}>{done === i ? <Check /> : <Copy />}</button></li>)}</ol>
}
