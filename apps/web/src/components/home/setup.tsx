'use client'
import { Check, Table, Upload, UserPlus, X, type LucideIcon } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { useState } from 'react'
import { api } from '@/lib/api'
import { useCan, useMe, useMembers } from '@/lib/data'
import { useUserSetting, type HomeSettings } from '@/lib/user-settings'
import { cn } from '@/lib/format'
import { rowsOf } from '@/lib/rows'
import { useQuery } from '@tanstack/react-query'
import { NewBoardDialog } from '@/components/boards/new-board'
import { useBoards } from '@/components/shell'
import { InviteDialog } from '@/components/settings/invite-dialog'
import { Button, IconButton } from '@/components/ui'

/** First-run checklist. Steps tick themselves off from what exists, not from what was clicked. */
export function Setup() {
  const me = useMe().data, can = useCan(), router = useRouter(), [home, save] = useUserSetting<HomeSettings>('home'); const [board, setBoard] = useState(false), [invite, setInvite] = useState(false)
  const admin = !!me && ['owner', 'admin'].includes(me.role), show = admin && !home.setup?.dismissed; const boards = useBoards(), members = useMembers()
  const invites = useQuery({ queryKey: ['invites'], queryFn: async () => rowsOf(await api.get<{ id: string }[]>('/org/invites')), enabled: show })
  if (!show || !boards.data || !members.data) return null
  const seen = home.setup?.seen ?? []
  const steps: { key: string; title: string; body: string; icon: LucideIcon; done: boolean; action: string; go: () => void }[] = [
    { key: 'board', title: 'Create your first board', body: 'Start from a template: tasks, a pipeline, a content calendar and more.', icon: Table, done: boards.data.length > 0, action: 'Choose a template', go: () => setBoard(true) },
    { key: 'import', title: 'Bring your data in', body: 'Spreadsheets or another tool. You check the mapping first, and can undo it.', icon: Upload, done: seen.includes('import'), action: 'Import data', go: () => { save({ setup: { ...home.setup, seen: [...new Set([...seen, 'import'])] } }); router.push('/import') } },
    { key: 'team', title: 'Invite your team', body: 'Work gets assigned, seen and finished when everyone is here.', icon: UserPlus, done: members.data.length > 1 || (invites.data?.length ?? 0) > 0, action: 'Invite people', go: () => setInvite(true) },
  ]
  const left = steps.filter((s) => !s.done).length, dismiss = () => save({ setup: { ...home.setup, dismissed: true } })
  return <section aria-label="Set up" className="card mb-6"><header className="flex items-center gap-2 border-b border-line py-1.5 pr-2 pl-4"><h2 className="text-sm">{left ? `Set up ${me!.org.name}` : `${me!.org.name} is ready`}</h2><span className="text-xs text-ink-3">{steps.length - left} of {steps.length} done</span><div className="ml-auto">{left ? <IconButton data-action="home.setup.hide-setup" label="Hide setup" icon={X} onClick={dismiss} /> : <Button data-action="home.setup.done" onClick={dismiss}>Done</Button>}</div></header>
    <ol className="grid divide-line max-md:divide-y md:grid-cols-3 md:divide-x">{steps.map((s) => <li key={s.key} data-item={s.key} className="flex flex-col items-start gap-1 p-4"><span className={cn('mb-1 grid size-6 place-items-center rounded-full', s.done ? 'bg-ok-soft text-ok' : 'bg-sunken text-ink-2')}>{s.done ? <Check className="size-3.5" strokeWidth={3} aria-label="Done" /> : <s.icon className="size-3.5" />}</span><h3 className="text-sm">{s.title}</h3><p className="flex-1 text-sm text-ink-2">{s.body}</p><Button data-action="home.setup.press" className="mt-2" onClick={s.go}>{s.action}</Button></li>)}</ol>
    {can('work', true) && <NewBoardDialog open={board} onOpenChange={setBoard} />}<InviteDialog open={invite} onOpenChange={setInvite} /></section>
}
