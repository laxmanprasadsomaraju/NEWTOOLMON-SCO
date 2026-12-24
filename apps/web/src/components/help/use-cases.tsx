'use client'
import Link from 'next/link'
import { useEffect, useState } from 'react'
import { useCan } from '@/lib/data'
import type { Module } from '@/lib/data'
import { ErrorState, PageFrame, Skeleton } from '@/components/ui'
export type UseCase = { id: string; group: string; title: string; who: string; result: string; needs?: Module; minutes: number; steps: { text: string; href?: string; shot?: string }[] }
/** Loaded on demand: the texts and picture names of every use case, written by `apps/web/e2e/use-cases.cjs`. */
export function useCases() { const [v, set] = useState<UseCase[]>(); useEffect(() => { void import('@/content/use-cases.json').then((m) => set(m.default as UseCase[])) }, []); return v }
export function UseCaseList({ find }: { find: string }) {
  const all = useCases(), can = useCan(), f = find.trim().toLowerCase(); if (!all) return <Skeleton className="h-40" />
  const shown = all.filter((c) => (!c.needs || can(c.needs)) && (!f || [c.title, c.who, c.result, c.group, ...c.steps.map((s) => s.text)].some((t) => t.toLowerCase().includes(f)))), groups = [...new Set(shown.map((c) => c.group))]
  if (!shown.length) return null
  return <section><h2 className="mb-1 text-lg">How to, step by step</h2><p className="mb-4 text-sm text-ink-2">Whole jobs from start to finish, with a picture of each step.</p><div className="grid gap-x-10 gap-y-7 md:grid-cols-2">{groups.map((g) => <div key={g}><h3 className="mb-1 text-sm text-ink-2">{g}</h3><ul className="divide-y divide-line border-y border-line">{shown.filter((c) => c.group === g).map((c) => <li key={c.id} data-item={c.id}><Link data-action="help.use-case" href={`/help/how-to/${c.id}`} className="block py-2 hover:text-accent-ink"><span className="block text-sm font-medium">{c.title}</span><span className="block text-sm text-ink-2">{c.result}</span></Link></li>)}</ul></div>)}</div></section>
}
export function UseCasePage({ id }: { id: string }) {
  const all = useCases(), c = all?.find((x) => x.id === id), crumbs = [{ label: 'Help', href: '/help' }]
  if (all && !c) return <PageFrame title="Help" crumbs={crumbs}><ErrorState error={new Error('There is no guide with this address.')} /></PageFrame>
  if (!c) return <PageFrame title="Help" crumbs={crumbs}><Skeleton className="h-96" /></PageFrame>
  return <PageFrame title={c.title} crumbs={crumbs}><article className="max-w-3xl"><p className="text-lg text-ink-2">{c.result}</p><p className="mt-1 text-sm text-ink-2">For {c.who}. About {c.minutes} minutes.</p>
    <ol className="mt-6 grid gap-8">{c.steps.map((s, i) => <li key={s.text} data-item={i} className="flex gap-4"><span className="grid size-7 shrink-0 place-items-center rounded-full bg-accent-soft text-sm font-medium text-accent-ink tabular-nums">{i + 1}</span><div className="min-w-0 flex-1"><p className="pt-0.5">{s.text}{s.href && <> <Link data-action="help.use-case.open-page" href={s.href} className="text-accent-ink underline">Open the page</Link></>}</p>
      {s.shot && <a data-action="help.use-case.picture" href={`/help/${s.shot}`} target="_blank" rel="noreferrer" className="mt-3 block"><img src={`/help/${s.shot}`} alt={`Screen for step ${i + 1}: ${s.text}`} loading="lazy" width={1280} height={800} className="h-auto w-full rounded-lg border border-line" /></a>}</div></li>)}</ol></article></PageFrame>
}
