'use client'
/** What was written down about the server: backups, practice restores, updates. Only says what was checked. */
import { Check, CircleAlert } from 'lucide-react'
import type { ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/api'
import { useAction } from '@/lib/data'
import { ago, date } from '@/lib/format'
import { bytes } from '@/components/media'
import { Button, ErrorState, Skeleton, Switch } from '@/components/ui'
import { Panel, Setting } from './parts'

type Run = { started_at: string; finished_at: string | null; ok: boolean | null; bytes: number | null; version: string | null; detail: string | null } | null
type State = { version: string; alone: boolean; backup: { last: Run; good: Run; every_hours: number; late: boolean }; practice: Run; update: Run; erased_waiting: number
  look: { on: boolean; at: string | null; ok: boolean | null; error: string | null; newest: string | null; newer: boolean; notes: string | null; url: string | null; published_at: string | null } }
const size = (n: number) => (n >= 1 << 30 ? `${(n / (1 << 30)).toFixed(1)} GB` : bytes(n)), when = (at?: string | null) => (at ? `${date(at, 'd MMM yyyy, HH:mm')} (${ago(at)})` : '')
function Fact({ ok, title, children, name }: { ok: boolean; title: string; children: ReactNode; name: string }) {
  return <li data-item={name} data-value={ok ? 'ok' : 'open'} className="flex items-start gap-3 py-3">{ok ? <Check aria-hidden className="mt-0.5 size-4 shrink-0 text-ok" /> : <CircleAlert aria-hidden className="mt-0.5 size-4 shrink-0 text-warn" />}<div className="min-w-0 flex-1"><p className="text-sm font-medium">{title}</p><div className="text-sm break-words text-ink-2">{children}</div></div></li>
}
export function Server() {
  const q = useQuery({ queryKey: ['server'], queryFn: () => api.get<State>('/org/server') }), look = useAction(() => api.post('/org/server/look', {}), ['server']), set = useAction((on: boolean) => api.patch('/org/server', { look_for_updates: on }), ['server'])
  if (q.error) return <ErrorState error={q.error} retry={() => q.refetch()} />; if (!q.data) return <Skeleton className="h-96" />
  const { backup: b, practice: p, look: l, update: u, version, erased_waiting } = q.data, every = b.every_hours === 24 ? 'every day' : `every ${b.every_hours} hours`, failed = b.last && !b.last.ok ? b.last : null
  return <>
    <Panel title="Backups" body={`This server should be backed up ${every}. Whoever runs it does that with deploy/backup.sh.`}><ul className="divide-y divide-line border-y border-line">
      <Fact name="backup" ok={!b.late} title={b.late ? (b.good ? 'The last backup is too old' : 'No backup is known') : 'The last backup is recent'}>{b.good ? <>Made {when(b.good.finished_at)}{b.good.bytes != null && `, ${size(b.good.bytes)}`}.</> : 'None was ever reported. If this server is backed up in another way, this page doesn’t know about it.'}</Fact>
      {failed && <Fact name="failed" ok={false} title="The last try failed">{when(failed.finished_at)}{failed.detail && `. ${failed.detail}.`}</Fact>}
      <Fact name="practice" ok={!!p?.ok} title={p ? (p.ok ? 'A practice restore worked' : 'A practice restore failed') : 'Restoring was never practised'}>{p ? <>{when(p.finished_at)}{p.detail && `. ${p.detail}.`}</> : 'A backup is only worth something if it can be put back. deploy/practice.sh tries that in a throwaway database.'}</Fact>
      {erased_waiting > 0 && <Fact name="erased" ok={false} title="Erased people are not on the list outside the database">{`${erased_waiting} ${erased_waiting === 1 ? 'erasure is' : 'erasures are'} waiting to be written down. If a backup were put back now, ${erased_waiting === 1 ? 'that person' : 'those people'} could come back with it. Whoever runs the server finds the reason in its log.`}</Fact>}
    </ul><p className="mt-3 text-sm text-ink-2">This shows when a backup was made on this server. Whether a copy is kept somewhere else isn&apos;t checked.</p></Panel>
    <Panel title="Updates" actions={<Button data-action="settings.server.look" loading={look.isPending} onClick={() => look.mutate(undefined)}>Look now</Button>}><ul className="divide-y divide-line border-y border-line">
      <Fact name="version" ok={!l.newer} title={`Version ${version} is running`}>{l.newer ? `Version ${l.newest} is out${l.published_at ? `, since ${date(l.published_at)}` : ''}.` : l.ok ? `The newest there is. Looked ${ago(l.at)}.` : l.at ? `${l.error}. Tried ${ago(l.at)}.` : 'Nobody has looked for a newer one.'}</Fact>
      {u && <Fact name="update" ok={!!u.ok} title={u.ok ? 'The last update worked' : 'The last update was taken back'}>{when(u.finished_at)}{u.detail && `. ${u.detail}.`.replace('..', '.')}</Fact>}</ul>
      {l.newer && <div className="mt-4 rounded-md bg-sunken p-4"><h3 className="text-sm font-medium">What changes in {l.newest}</h3><p className="mt-1 max-h-72 overflow-y-auto text-sm break-words whitespace-pre-wrap" tabIndex={0}>{l.notes || 'The release says nothing about it.'}</p>{l.url && <a data-action="settings.server.notes" href={l.url} target="_blank" rel="noreferrer" className="mt-2 inline-block text-sm underline underline-offset-2">Read it on the web</a>}<p className="mt-3 border-t border-line pt-3 text-sm text-ink-2">To install it, whoever runs the server calls <span className="font-mono text-xs">deploy/update.sh</span>. It makes a backup first, and goes back by itself if the new version doesn&apos;t work.</p></div>}
      <div className="mt-3"><Setting label="Look for updates once a day" hint="Asks the public list of releases. It says nothing about your organisation; the list sees this server's address, like any website does."><Switch data-action="settings.server.look-daily" label="Look for updates once a day" checked={l.on} disabled={set.isPending} onChange={(x) => set.mutate(x)} /></Setting></div></Panel>
  </>
}
