'use client'
import { useParams } from 'next/navigation'
import type { ReactNode } from 'react'
import { cn } from '@/lib/format'
import { DocTree } from './tree'
/** Tree beside the page. On a phone they take turns: the tree is /docs, a page is /docs/[id]. */
export function DocsShell({ children }: { children: ReactNode }) {
  const id = useParams<{ id?: string }>().id
  return <div className="flex h-full"><aside className={cn('no-print w-full shrink-0 border-r border-line md:w-64', id && 'max-md:hidden')}><DocTree /></aside><div className={cn('min-w-0 flex-1 bg-surface', !id && 'max-md:hidden')}>{children}</div></div>
}
