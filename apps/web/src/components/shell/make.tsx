'use client'
/** What the New menu opens. Loaded when it is needed, so that no page waits for it. */
import { usePathname } from 'next/navigation'
import { useMemo } from 'react'
import { iso } from '@/lib/format'
import { useMe } from '@/lib/data'
import type { Kind } from '@/lib/documents'
import { NewTask } from '@/components/boards/new-task'
import { CreateDialog } from '@/components/calendar/create-dialog'
import { useCalendar } from '@/components/calendar/use-calendar'
import { NewDocument } from '@/components/finance/new-document'
import { NewProject } from '@/components/projects/new-project'

export type Make = 'task' | 'time' | 'meeting' | 'off' | 'project' | Extract<Kind, 'quote' | 'invoice' | 'bill'>
const HALF = 30 * 60_000
export function Making({ what, name, onClose }: { what: Make; name?: string; onClose: () => void }) {
  const path = usePathname()
  if (what === 'task') return <NewTask open name={name} path={path} onClose={onClose} />
  if (what === 'project') return <NewProject open onOpenChange={onClose} defaults={name ? { name } : undefined} />
  if (what === 'quote' || what === 'invoice' || what === 'bill') return <Doc kind={what} onClose={onClose} />
  return <Day what={what} onClose={onClose} />
}
function Doc({ kind, onClose }: { kind: Kind; onClose: () => void }) { return <NewDocument kind={kind} open onOpenChange={onClose} /> }
/** Logged: the hour that just ended. A meeting: the next half hour. Days off: from today. */
function Day({ what, onClose }: { what: 'time' | 'meeting' | 'off'; onClose: () => void }) {
  const me = useMe().data!.user.id, today = iso(new Date()), cal = useCalendar({ from: today, to: today, layers: 'holidays' }), tz = cal.data?.timezone ?? (cal.error ? Intl.DateTimeFormat().resolvedOptions().timeZone : undefined)
  const draft = useMemo(() => { const last = Math.floor(Date.now() / HALF) * HALF; return what === 'off' ? { user: me, start_date: today, end_date: today } : what === 'time' ? { user: me, start: new Date(last - 2 * HALF), end: new Date(last) } : { user: me, who: [], start: new Date(last + HALF), end: new Date(last + 2 * HALF) } }, [what, me, today])
  return <CreateDialog draft={tz ? draft : null} tz={tz ?? 'UTC'} onClose={onClose} />
}
