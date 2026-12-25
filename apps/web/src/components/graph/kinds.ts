'use client'
import { useQuery } from '@tanstack/react-query'
import { useCallback } from 'react'
import { api } from '@/lib/api'
import { useCan, useSchema } from '@/lib/data'
import { human } from '@/lib/format'
import { colorOf, type Ontology } from '@/lib/ontology'
export type KindOf = (type: string) => { name: string; plural: string; icon: string; color: string }
/** One colour and icon per kind, the same wherever records are drawn together. */
const KINDS: Record<string, [string, string, string, string]> = {
  company: ['Client', 'Clients', 'building-2', '#c2571a'], contact: ['Contact', 'Contacts', 'contact', '#a8632b'], deal: ['Deal', 'Deals', 'handshake', '#c93b78'], project: ['Project', 'Projects', 'briefcase', '#0f7a5f'], document: ['Quote or invoice', 'Quotes and invoices', 'receipt-text', '#94700a'], agreement: ['Agreement', 'Agreements', 'file-signature', '#7d4fd0'],
  board: ['Board', 'Boards', 'table', '#1f6fd0'], item: ['Item', 'Items', 'square-check', '#3f7fae'], user: ['Person', 'People', 'user', '#5b6ad6'], doc: ['Doc', 'Docs', 'file-text', '#157f8c'], file: ['File', 'Files', 'paperclip', '#6f7872'], activity: ['Meeting or call', 'Meetings and calls', 'phone-call', '#a3478f'], time_entry: ['Time entry', 'Time', 'timer', '#157f8c'],
}
export function useKinds(): KindOf {
  const can = useCan()('ontology'), res = useSchema().data?.resources, onto = useQuery({ queryKey: ['ontology'], enabled: can, queryFn: () => api.get<Ontology>('/ontology'), staleTime: 60_000 }).data
  return useCallback((type) => {
    const k = KINDS[type]; if (k) return { name: k[0], plural: k[1], icon: k[2], color: k[3] }
    const o = onto?.objects.find((x) => x.key === type), r = res?.find((x) => x.singular === type); return { name: o?.name ?? human(type), plural: o?.plural ?? r?.label ?? human(type), icon: o?.icon ?? r?.icon ?? 'square', color: colorOf(o) }
  }, [onto, res])
}
