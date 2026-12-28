'use client'
/** What people see while an owner has switched something off. */
import { OctagonPause } from 'lucide-react'
import Link from 'next/link'
import { useEffect } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { api } from '@/lib/api'
import { useAction, type Me } from '@/lib/data'
import { DOORS } from '@/components/settings/emergency'
import { Button } from '@/components/ui'

export function StopBanner({ me }: { me: Me }) {
  const on = me.stops ?? []; if (!on.length) return null
  const what = on.map((s) => (s.kind === 'project' ? s.project ?? DOORS.project.short : DOORS[s.kind].short)), admin = me.role === 'owner' || me.role === 'admin'
  return <div role="status" data-region="shell.stopped" className="no-print flex shrink-0 items-center gap-2.5 bg-ink px-4 py-2 text-sm text-surface"><OctagonPause aria-hidden className="size-4 shrink-0" /><p className="min-w-0 flex-1"><span className="font-medium">Switched off for now:</span> {what.join(', ')}.</p>{admin && <Link data-action="shell.stopped.open" href="/settings/emergency" className="shrink-0 font-medium underline underline-offset-2">{me.role === 'owner' ? 'Switch on again' : 'Look'}</Link>}</div>
}
/** The whole organisation is closed to this person. They keep their session, so they are back in the moment it opens. */
export function Closed({ message, busy }: { message: string; busy: boolean }) {
  const out = useAction(() => api.post('/auth/logout')), qc = useQueryClient(), retry = () => void qc.invalidateQueries()
  useEffect(() => { const t = setInterval(() => void qc.invalidateQueries({ queryKey: ['me'] }), 20_000); return () => clearInterval(t) }, [qc])
  return <main id="main" className="grid h-dvh place-items-center px-6"><div role="status" className="grid max-w-sm justify-items-center gap-3 text-center"><OctagonPause aria-hidden className="size-7 text-ink-2" /><h1 className="text-lg font-semibold">Closed for now</h1><p className="text-ink-2">{message} Nothing of yours is lost.</p><div className="mt-2 flex gap-2"><Button data-action="shell.closed.retry" variant="primary" loading={busy} onClick={retry}>Try again</Button><Button data-action="shell.closed.sign-out" loading={out.isPending} onClick={() => out.mutate(undefined, { onSettled: () => location.assign('/login') })}>Sign out</Button></div></div></main>
}
