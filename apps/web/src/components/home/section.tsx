'use client'
import Link from 'next/link'
import type { ReactNode } from 'react'
import { Button, Skeleton } from '@/components/ui'
/** A titled block on the home page. Loading keeps the shape of a list; errors stay inside the block that failed. */
export function Section({ title, href, more = 'See all', children, end }: { title: string; href?: string; more?: string; children: ReactNode; end?: ReactNode }) {
  return <section aria-label={title}><div className="mb-1.5 flex h-7 items-center gap-2"><h2 className="text-sm">{title}</h2>{end}{href && <Link data-action="home.section.link" href={href} className="ml-auto text-xs text-ink-2 hover:text-ink hover:underline">{more}</Link>}</div>{children}</section>
}
export function Rows<T>({ q, empty, children, count = 4 }: { q: { data?: T[]; error: unknown; isPending: boolean; refetch: () => unknown }; empty: ReactNode; children: (row: T) => ReactNode; count?: number }) {
  if (q.error) return <p className="card flex items-center gap-2 px-3 py-2.5 text-sm text-ink-2">Couldn't load this. <Button data-action="home.section.try-again" variant="link" onClick={() => q.refetch()}>Try again</Button></p>
  if (q.isPending) return <div className="card grid gap-3 p-3">{Array.from({ length: count }, (_, i) => <Skeleton key={i} className="h-4" />)}</div>
  return q.data?.length ? <ul className="card divide-y divide-line overflow-hidden">{q.data.map(children)}</ul> : <p className="card px-3 py-4 text-sm text-ink-2">{empty}</p>
}
export const RowLink = ({ href, children }: { href: string; children: ReactNode }) => <Link data-action="home.section.row-link.link" href={href} className="flex min-h-9 items-center gap-2.5 px-3 py-1.5 text-sm hover:bg-hover">{children}</Link>
