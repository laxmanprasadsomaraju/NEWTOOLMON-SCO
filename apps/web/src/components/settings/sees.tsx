'use client'
import { Building2, FileText, FolderKanban, Handshake, SquareKanban } from 'lucide-react'
import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import { Dialog, ErrorState, Pill, Skeleton } from '@/components/ui'
import { MODULES, type Level } from './access'
import { reachLabel } from './bundles'
type Seen = { total: number; first: { id: string; name: string }[] }
type Effective = { role: string; reach: string; modules: { module: string; access: Level; from: string[] }[]; bundles: { id: string; name: string; color: string; through_team: string | null; direct: boolean }[]; sees: Record<'companies' | 'projects' | 'deals' | 'documents' | 'boards', Seen> }
const KINDS = [['companies', 'Companies', Building2], ['projects', 'Projects', FolderKanban], ['deals', 'Deals', Handshake], ['documents', 'Quotes, invoices and bills', FileText], ['boards', 'Boards', SquareKanban]] as const
/** Answers "why can't they see it?" The engine looks with that person's own rights, so this can't disagree with what they get. */
export function SeesDialog({ user, name, onClose }: { user: string; name: string; onClose: () => void }) {
  const q = useQuery({ queryKey: ['members', user, 'access'], queryFn: () => api.get<Effective>(`/org/members/${user}/access`) }), e = q.data
  return <Dialog data-action="settings.sees.what-can-see" open onOpenChange={onClose} title={`What ${name} can see`}>{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !e ? <Skeleton className="h-72" /> : <div className="grid gap-5">
    <p className="text-sm">{reachLabel(e.reach)}{e.bundles.length > 0 && <span className="mt-2 flex flex-wrap gap-1.5">{e.bundles.map((b) => <Pill key={b.id}><span className="size-2 rounded-full" style={{ background: b.color }} />{b.name}{b.through_team && !b.direct && `, through ${b.through_team}`}</Pill>)}</span>}</p>
    <ul className="divide-y divide-line border-y border-line">{KINDS.map(([k, l, I]) => <li key={k} className="flex items-start gap-3 py-2"><I className="mt-0.5 size-4 shrink-0 text-ink-3" /><div className="min-w-0 flex-1"><p className="text-sm font-medium">{l}</p>{e.sees[k].first.length > 0 && <p className="truncate text-sm text-ink-2">{e.sees[k].first.map((x) => x.name).join(', ')}{e.sees[k].total > e.sees[k].first.length && '…'}</p>}</div><span className="text-sm tabular-nums">{e.sees[k].total}</span></li>)}</ul>
    <table className="w-full text-sm"><thead className="text-left text-xs text-ink-3"><tr className="border-b border-line"><th className="h-8 font-medium">Area</th><th className="font-medium">Access</th><th className="font-medium">Comes from</th></tr></thead><tbody>{e.modules.map((m) => <tr key={m.module} className="border-b border-line"><td className="py-1.5">{MODULES.find((x) => x[0] === m.module)?.[1] ?? m.module}</td><td>{{ none: 'None', read: 'Can see', write: 'Can edit' }[m.access]}</td><td className="text-ink-2">{m.from.join(', ')}</td></tr>)}</tbody></table>
  </div>}</Dialog>
}
