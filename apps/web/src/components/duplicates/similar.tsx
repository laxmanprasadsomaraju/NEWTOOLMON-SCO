'use client'
import { useQuery } from '@tanstack/react-query'
import { Copy } from 'lucide-react'
import Link from 'next/link'
import { useEffect, useState } from 'react'
import { api } from '@/lib/api'
import { COVERED, LEVEL, why, type Similar as Hit, type Summary } from '@/lib/duplicates'
import { num } from '@/lib/format'
import { Pill } from '@/components/ui'
type Found = { matches: Hit[]; blocked: boolean }
/** Records like the one being typed in. Asks once typing pauses. */
export function useSimilar(resource: string, values: Record<string, unknown>, on: boolean) {
  const now = JSON.stringify(Object.fromEntries(Object.entries(values).filter(([, v]) => v !== '' && v !== null && v !== undefined))), [data, setData] = useState('')
  useEffect(() => { const t = setTimeout(() => setData(now), 350); return () => clearTimeout(t) }, [now])
  const active = on && COVERED.includes(resource)
  return useQuery({ queryKey: ['duplicates', 'check', resource, data], enabled: active && data.length > 2, staleTime: 10_000, placeholderData: (old: Found | undefined) => old, retry: false, queryFn: () => api.post<Found>('/duplicates/check', { resource, data: JSON.parse(data) }) }).data
}
export function Similar({ found, noun, onLeave }: { found?: Found; noun: string; onLeave: () => void }) {
  const near = found?.matches.filter((m) => m.level !== 'possible') ?? []; if (!near.length) return null
  return <div role="status" className="sticky bottom-0 z-10 rounded-md border border-warn/40 bg-warn-soft px-3 py-2.5 text-sm shadow-1 sm:col-span-2"><p className="font-medium">{found!.blocked ? `This ${noun} already exists. Open it instead.` : `Looks like ${near.length === 1 ? 'one' : `${near.length}`} you already have. Open it, or create anyway.`}</p>
    <ul className="mt-1.5 grid gap-1">{near.slice(0, 3).map((m) => <li key={m.id} data-item={m.id} className="flex flex-wrap items-baseline gap-x-2"><Link data-action="duplicates.similar.open" href={m.url} onClick={onLeave} className="font-medium text-accent underline underline-offset-2">{m.title || 'Untitled'}</Link><span className="text-ink-2">{why(m.reasons)}</span></li>)}</ul></div>
}
export const useSummary = () => useQuery({ queryKey: ['duplicates', 'summary'], queryFn: () => api.get<Summary>('/duplicates/summary'), staleTime: 60_000 })
/** A quiet way from a list to its duplicates, when there are any. */
export function DuplicatesLink({ resource }: { resource: string }) {
  const n = useSummary().data?.data.find((x) => x.resource === resource)?.open; if (!n) return null
  return <Link data-action="duplicates.from-list" href={`/duplicates?type=${resource}`} className="inline-flex h-7.5 items-center gap-1.5 rounded-md px-2 text-sm font-medium text-ink-2 hover:bg-hover hover:text-ink"><Copy className="size-4" />{num(n)} possible duplicate{n === 1 ? '' : 's'}</Link>
}
export const LevelPill = ({ level }: { level: Hit['level'] }) => <Pill color={LEVEL[level].color}>{LEVEL[level].label}</Pill>
