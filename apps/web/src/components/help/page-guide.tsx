'use client'
import { usePathname } from 'next/navigation'
import { ArrowRight, Crosshair, CircleHelp, Eye, X } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useState } from 'react'
import guides from '@/content/guides.json'
import { usePage } from '@/lib/page'
import { useUserSetting } from '@/lib/user-settings'
import { showNames } from '@/components/shell/names'
import { Button, Drawer, IconButton, Tip } from '@/components/ui'
import type { UseCase } from './use-cases'

export type GuideStep = { text: string; at?: string }
export type PageGuide = { title: string; what: string; steps: GuideStep[]; cases: string[] }
type Tips = { seen?: string[]; off?: boolean }
const ALL = guides as Record<string, PageGuide>
export const guideFor = (page: string): PageGuide | undefined => ALL[page]
/** One settings page can have its own guide; the others share one. */
const useGuidePage = () => { const path = usePathname(), page = usePage(); return ALL[path] ? path : page }
/** The visible control with this id, or nothing when this person or this moment doesn't have it. */
/** An open list has no button of its own: its search box stands for it. */
const find = (id?: string) => id ? [...document.querySelectorAll<HTMLElement>(`[data-action="${id}"], [data-action="${id}.search"]`)].find((e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && r.right > 0 && r.left < innerWidth }) : undefined
export const showTour = (steps: GuideStep[]) => window.dispatchEvent(new CustomEvent('ks:tour', { detail: steps }))

/** The help for the page you are on: a button that is always in the same place, and a line of introduction the first time. */
export function PageHelp() {
  const page = useGuidePage(), g = guideFor(page), [open, setOpen] = useState(false), [cases, setCases] = useState<UseCase[]>([]), [here, setHere] = useState<Set<string>>(new Set())
  useEffect(() => setOpen(false), [page])
  useEffect(() => { if (!open || !g) return; setHere(new Set(g.steps.flatMap((s) => find(s.at) ? [s.at!] : []))); void import('@/content/use-cases.json').then((m) => setCases((m.default as UseCase[]).filter((c) => g.cases.includes(c.id)))) }, [open, g])
  return <><Tip label="How this page works"><Button data-action="shell.page-help" variant="ghost" size="icon" aria-label="How this page works" aria-expanded={open} onClick={() => setOpen(!open)}><CircleHelp /></Button></Tip>
    <Drawer data-action="shell.page-help.panel" open={open} onOpenChange={setOpen} title={`Help: ${g?.title ?? 'this page'}`} width="w-[min(380px,100vw)]"><header className="flex items-center gap-2 border-b border-line py-2 pr-2 pl-5"><h2 className="flex-1 text-base">{g?.title ?? 'Help'}</h2><IconButton data-action="shell.page-help.close" label="Close" icon={X} onClick={() => setOpen(false)} /></header>
      <div className="grid min-h-0 flex-1 content-start gap-6 overflow-y-auto px-5 py-4"><p className="text-ink-2">{g?.what ?? 'This page has no guide of its own yet. The help centre covers the whole product.'}</p>
        {!!g?.steps.length && <section><h3 className="mb-1 text-sm">What you can do here</h3><ol className="divide-y divide-line">{g.steps.map((s, i) => <li key={s.text} data-item={i} className="flex items-start gap-3 py-2.5 text-sm"><span className="w-4 shrink-0 text-ink-3 tabular-nums">{i + 1}</span><span className="flex-1">{s.text}</span>{s.at && here.has(s.at) && <Button data-action="shell.page-help.show-me" size="sm" icon={Eye} onClick={() => { setOpen(false); showTour([s]) }}>Show me</Button>}</li>)}</ol>
          {here.size > 1 && <Button data-action="shell.page-help.tour" className="mt-3" variant="primary" onClick={() => { setOpen(false); showTour(g.steps) }}>Show me around</Button>}</section>}
        {!!cases.length && <section><h3 className="mb-1 text-sm">Step by step, with pictures</h3><ul className="divide-y divide-line">{cases.map((c) => <li key={c.id} data-item={c.id}><Link data-action="shell.page-help.use-case" href={`/help/how-to/${c.id}`} className="flex items-center gap-2 py-2.5 text-sm hover:text-accent-ink"><span className="flex-1">{c.title}</span><ArrowRight className="size-3.5 text-ink-3" /></Link></li>)}</ul></section>}
        <Link data-action="shell.page-help.all" href="/help" className="text-sm link">Open the help centre</Link><Button data-action="shell.page-help.names" icon={Crosshair} className="justify-self-start" onClick={() => { setOpen(false); showNames() }}>Show element names</Button></div></Drawer></>
}
export function PageTip() {
  const page = useGuidePage(), g = guideFor(page), [tips, save] = useUserSetting<Tips>('tips'), [has, setHas] = useState(false)
  const show = !!g && g.steps.length > 0 && !tips.off && !tips.seen?.includes(page), done = () => save({ seen: [...new Set([...(tips.seen ?? []), page])] })
  useEffect(() => { setHas(false); if (!show) return; const t = setInterval(() => { if (g!.steps.some((s) => find(s.at))) { setHas(true); clearInterval(t) } }, 500); return () => clearInterval(t) }, [show, g])
  if (!show) return null
  return <div role="note" className="no-print flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 border-b border-line bg-accent-soft px-4 py-1.5 text-sm text-accent-ink sm:px-6"><p className="min-w-[min(100%,16rem)] flex-1">{g.what}</p>
    {has && <Button data-action="shell.tip.show-me-around" size="sm" onClick={() => { done(); showTour(g.steps) }}>Show me around</Button>}<Button data-action="shell.tip.no-more-tips" size="sm" variant="ghost" onClick={() => save({ off: true })}>No more tips</Button><IconButton data-action="shell.tip.close" label="Close this tip" icon={X} onClick={done} /></div>
}
/** Points at real controls one after the other. The page stays usable underneath, so people can try as they go. */
export function Tour() {
  const [steps, setSteps] = useState<GuideStep[]>([]), [i, setI] = useState(0), [box, setBox] = useState<DOMRect | null>(null), page = useGuidePage(), s = steps[i], end = () => setSteps([])
  useEffect(() => { const on = (e: Event) => { const all = (e as CustomEvent<GuideStep[]>).detail.filter((x) => find(x.at)); setI(0); setSteps(all) }; addEventListener('ks:tour', on); return () => removeEventListener('ks:tour', on) }, [])
  useEffect(() => { setSteps([]) }, [page])
  useEffect(() => {
    if (!s) return; find(s.at)?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
    const place = () => setBox((old) => { const r = find(s.at)?.getBoundingClientRect() ?? null; return old && r && old.x === r.x && old.y === r.y && old.width === r.width && old.height === r.height ? old : r }); place(); const t = setInterval(place, 150)
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') setSteps([]) }; addEventListener('keydown', key); return () => { clearInterval(t); removeEventListener('keydown', key) }
  }, [s])
  if (!s) return null
  const W = Math.min(320, innerWidth - 24), below = !box || box.bottom + 170 < innerHeight, left = box ? Math.min(Math.max(12, box.left + box.width / 2 - W / 2), innerWidth - W - 12) : innerWidth - W - 12, last = i === steps.length - 1
  return <>{box && <div aria-hidden className="pointer-events-none fixed z-[60] rounded-lg ring-3 ring-accent transition-all duration-150 motion-reduce:transition-none" style={{ left: box.left - 5, top: box.top - 5, width: box.width + 10, height: box.height + 10, boxShadow: '0 0 0 9999px rgb(0 0 0 / .28)' }} />}
    <div role="dialog" aria-label="Guide" className="fixed z-[61] rounded-xl border border-line bg-raised p-4 shadow-2" style={{ left, width: W, ...(box ? below ? { top: box.bottom + 14 } : { bottom: innerHeight - box.top + 14 } : { bottom: 24 }) }}><p aria-live="polite" className="text-sm">{s.text}</p>
      <div className="mt-3 flex items-center gap-2">{steps.length > 1 && <span className="text-xs text-ink-3 tabular-nums">{i + 1} of {steps.length}</span>}<span className="flex-1" />{i > 0 && <Button data-action="shell.tour.back" size="sm" onClick={() => setI(i - 1)}>Back</Button>}{!last && <Button data-action="shell.tour.stop" size="sm" variant="ghost" onClick={end}>Stop</Button>}<Button data-action="shell.tour.next" size="sm" variant="primary" autoFocus onClick={() => last ? end() : setI(i + 1)}>{last ? 'Got it' : 'Next'}</Button></div></div></>
}
