'use client'
import { Bot, Copy } from 'lucide-react'
import { useQuery } from '@tanstack/react-query'
import { api, qs } from '@/lib/api'
import { cn } from '@/lib/format'
import { inWords, STATUS_WORD, type Agent, type Gallery, type Sees, type Setup, type Words } from '@/lib/agents'
import { useRows } from '@/lib/rows'
import { copy } from '@/components/settings/invite-dialog'
import { IconButton, Pill, Tabs } from '@/components/ui'
import { useState } from 'react'

export const useAgents = (all: boolean, ended: boolean) => useRows<Agent>(['agents', 'list', all, ended], `/agents${qs({ all: all || undefined, ended: ended || undefined })}`)
export const useAgent = (id: string | null, poll?: number) => useQuery({ queryKey: ['agents', 'one', id], queryFn: () => api.get<Agent>(`/agents/${id}`), enabled: !!id, refetchInterval: poll })
export const useGallery = (q = '') => useQuery({ queryKey: ['agent-templates', q], queryFn: () => api.get<Gallery>(`/agent-templates${qs({ q })}`), staleTime: Infinity, placeholderData: (x) => x })

export const Face = ({ color, size = 28 }: { color: string; size?: number }) => <span aria-hidden className="grid shrink-0 place-items-center rounded-md text-white" style={{ background: color, width: size, height: size }}><Bot style={{ width: size * 0.6, height: size * 0.6 }} /></span>
export const State = ({ a }: { a: Agent }) => <Pill color={a.status === 'active' ? 'var(--ok)' : undefined}>{STATUS_WORD[a.status]}</Pill>
/** What it may do, in lines somebody can read before they say yes to it. */
export function InWords({ w, most, className }: { w: Words; most?: number; className?: string }) {
  return <dl className={cn('grid gap-x-3 gap-y-1 text-sm sm:grid-cols-[8.5rem_minmax(0,1fr)]', className)}>{inWords(w, most).map((l) => <div key={l.key} className="contents"><dt className="text-ink-3 max-sm:mt-1">{l.label}</dt><dd>{l.text}</dd></div>)}</dl>
}
export const Lacks = ({ l }: { l?: string[] }) => l?.length ? <p role="note" className="rounded-md bg-sunken px-3 py-2 text-sm text-ink-2">You have less access yourself in {l.join(', ')}. It gets what you have there, never more.</p> : null
const KINDS: Record<string, string> = { companies: 'Companies', contacts: 'Contacts', deals: 'Deals', projects: 'Projects', boards: 'Boards', documents: 'Quotes, invoices and bills', agreements: 'Agreements', time_entries: 'Time entries' }
/** Counts and first names, read by the engine with exactly the rights the agent has. */
export const SeesList = ({ sees }: { sees: Sees }) => <ul className="divide-y divide-line border-y border-line">{Object.entries(KINDS).map(([k, l]) => { const s = sees[k]; return s && <li key={k} className="flex items-start gap-3 py-2 text-sm"><div className="min-w-0 flex-1"><p className="font-medium">{l}</p>{s.first.length > 0 && <p className="truncate text-ink-2">{s.first.map((x) => x.name).filter(Boolean).join(', ')}{s.total > s.first.length && '…'}</p>}</div><span className={cn('tabular-nums', !s.total && 'text-ink-3')}>{s.total || 'nothing'}</span></li> })}</ul>
/** Settings to paste, one tab for each kind of program. */
export function Setups({ setups }: { setups: Setup[] }) {
  const [at, setAt] = useState(setups[0]!.key), s = setups.find((x) => x.key === at) ?? setups[0]!
  return <div><Tabs data-action="agents.connect.program" value={at} onChange={setAt} tabs={setups.map((x) => ({ value: x.key, label: x.name }))} /><p className="mt-3 mb-2 text-sm text-ink-2">{s.about}</p><div className="relative"><pre data-item="setup" className="max-h-72 overflow-auto rounded-md bg-sunken p-3 pr-11 font-mono text-xs leading-relaxed">{s.text}</pre><IconButton data-action="agents.connect.copy" data-value={s.key} label={`Copy for ${s.name}`} icon={Copy} className="absolute top-1.5 right-1.5" onClick={() => copy(s.text)} /></div></div>
}
