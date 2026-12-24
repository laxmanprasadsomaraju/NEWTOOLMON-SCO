'use client'
import { RichText } from '@payloadcms/richtext-lexical/react'
import Link from 'next/link'
import { useEffect, useState, type ComponentProps } from 'react'
import { useArticle, useContent, type Article } from '@/lib/cms'
import { useCan, useMe } from '@/lib/data'
import { ago } from '@/lib/format'
import { Empty, ErrorState, PageFrame, SearchInput, Skeleton } from '@/components/ui'
import { GUIDES, SHORTCUTS } from './content'
import { UseCaseList } from './use-cases'
export function Help() {
  const q = useContent<Article>('articles', { sort: 'title', depth: 0 }), can = useCan(), role = useMe().data?.role, admin = role === 'owner' || role === 'admin', [find, setFind] = useState(''), [mac, setMac] = useState(false), f = find.trim().toLowerCase(), has = (...s: (string | null | undefined)[]) => !f || s.some((x) => x?.toLowerCase().includes(f)); useEffect(() => setMac(/Mac|iP/.test(navigator.platform)), [])
  const articles = (q.data ?? []).filter((a) => has(a.title, a.summary, a.category)), cats = [...new Set(articles.map((a) => a.category?.trim() || 'Guides'))].sort(), guides = GUIDES.filter((g) => (!g.needs || can(g.needs)) && has(g.title, ...g.steps.map((s) => s.text))), keys = SHORTCUTS.map((s) => ({ ...s, keys: s.keys.filter(([, l]) => has(l, s.title)) })).filter((s) => s.keys.length)
  return <PageFrame title="Help" toolbar={<SearchInput data-action="help.search-help" value={find} onChange={setFind} placeholder="Search help" />}><div className="grid max-w-5xl gap-10">
    {!!articles.length && <section><h2 className="mb-3 text-lg">From your organisation</h2><div className="grid gap-6 sm:grid-cols-2">{cats.map((c) => <div key={c}><h3 className="mb-1 text-sm text-ink-2">{c}</h3><ul>{articles.filter((a) => (a.category?.trim() || 'Guides') === c).map((a) => <li key={a.id} data-item={a.id}><Link data-action="help.open-help" href={`/help/${a.id}`} className="block border-b border-line py-2 hover:bg-hover"><span className="text-sm font-medium">{a.title}</span>{a.summary && <span className="block text-sm text-ink-2">{a.summary}</span>}</Link></li>)}</ul></div>)}</div></section>}
    {q.error && <p role="status" className="text-sm text-ink-2">Your organisation&apos;s own articles could not be loaded. <button data-action="help.try-again" className="text-accent-ink underline" onClick={() => q.refetch()}>Try again</button></p>}
    {!!guides.length && <section><h2 className="mb-3 text-lg">Getting started</h2><div className="grid gap-x-10 gap-y-7 md:grid-cols-2">{guides.map((g) => <div key={g.title}><h3 className="text-base">{g.title}</h3><ol className="mt-1.5 grid list-decimal gap-1.5 pl-5 text-sm text-ink-2">{g.steps.map((s) => <li key={s.text} data-item={s.text}>{s.text}{s.href && <> <Link data-action="help.link" href={s.href} className="whitespace-nowrap text-accent-ink underline">{s.link}</Link></>}</li>)}</ol></div>)}</div></section>}
    <UseCaseList find={find} />
    {!!keys.length && <section><h2 className="mb-3 text-lg">Keyboard</h2><div className="grid gap-x-10 gap-y-7 md:grid-cols-2">{keys.map((s) => <div key={s.title}><h3 className="mb-1 text-sm text-ink-2">{s.title}</h3><dl>{s.keys.map(([k, l]) => <div key={l} className="flex items-center gap-3 border-b border-line py-1.5 text-sm"><dt className="flex-1">{l}</dt><dd className="flex gap-1">{k.map((x) => <kbd key={x} className="rounded border border-line-strong bg-raised px-1.5 py-0.5 font-mono text-xs">{x === 'mod' ? (mac ? '⌘' : 'Ctrl') : x}</kbd>)}</dd></div>)}</dl></div>)}</div></section>}
    {!!f && !articles.length && !guides.length && !keys.length && <p className="text-sm text-ink-2">No other guide or shortcut matches “{find}”.</p>}{admin && !f && <p className="text-sm text-ink-2">Write guides for your own team in the <a data-action="help.content-admin" className="text-accent-ink underline" href="/admin/collections/articles" target="_blank" rel="noreferrer">content admin</a>. They appear at the top of this page.</p>}</div></PageFrame>
}
export function HelpArticle({ id }: { id: string }) {
  const q = useArticle(id), a = q.data, crumbs = [{ label: 'Help', href: '/help' }]
  if (q.error) return <PageFrame title="Help" crumbs={crumbs}><ErrorState error={q.error} retry={() => q.refetch()} /></PageFrame>; if (!a) return <PageFrame title="Help" crumbs={crumbs}><Skeleton className="h-96" /></PageFrame>
  return <PageFrame title={a.title} crumbs={crumbs}><article className="max-w-prose">{a.summary && <p className="mb-5 text-lg text-ink-2">{a.summary}</p>}<div className="prose-ks">{a.body ? <RichText data={a.body as ComponentProps<typeof RichText>['data']} /> : <p>This article has no text yet.</p>}</div><p className="mt-8 text-xs text-ink-3">Updated {ago(a.updatedAt)}</p></article></PageFrame>
}
