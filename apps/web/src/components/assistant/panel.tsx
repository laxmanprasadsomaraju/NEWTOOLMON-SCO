'use client'
/** The assistant beside whatever page is open. On a wide screen it takes a column of its own, on a small one the whole screen. */
import { History, Maximize2, MessageCirclePlus, Sparkles, X } from 'lucide-react'
import { usePathname } from 'next/navigation'
import { useEffect, useState } from 'react'
import { openAssistant, usePanel } from '@/lib/assistant'
import { useMe } from '@/lib/data'
import { cn } from '@/lib/format'
import { useWide } from '@/lib/use-wide'
import { Button, IconButton, Tip } from '@/components/ui'
import { useOpen } from '@/components/shell/panes'
import { Chats } from './chats'
import { Talk, useAssistant } from './talk'

/** Shown where there is something to ask: to everyone once it is on, and to admins so they can switch it on. */
export function AssistantButton() {
  const guest = useMe().data?.role === 'guest', s = useAssistant(!guest).data, open = usePanel((x) => x.open), path = usePathname(); if (guest || !s || (!s.ready && !s.can_change) || path.startsWith('/assistant')) return null
  return <Tip label="Ask the assistant (⌘J)"><Button data-action="shell.assistant" variant="ghost" size="icon" aria-label="Ask the assistant" aria-expanded={open} className={cn(open && 'bg-hover text-ink')} onClick={() => (open ? usePanel.setState({ open: false }) : openAssistant())}><Sparkles /></Button></Tip>
}
export function AssistantPanel() {
  const { open, chat } = usePanel(), wide = useWide(), path = usePathname(), guest = useMe().data?.role === 'guest', on = open && !guest && !path.startsWith('/assistant'), [list, setList] = useState(false), pages = useOpen(), close = () => usePanel.setState({ open: false }), go = (id: string | null) => { usePanel.setState({ chat: id }); setList(false) }
  useEffect(() => { const key = (e: KeyboardEvent) => { if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'j') { e.preventDefault(); usePanel.setState((x) => ({ open: !x.open })) } }; addEventListener('keydown', key); return () => removeEventListener('keydown', key) }, [])
  // On a small screen it covers the page, so following a link closes it.
  useEffect(() => { if (!wide) close() }, [path]) // eslint-disable-line react-hooks/exhaustive-deps -- only when the page changes
  if (!on) return null
  return <aside aria-label="Assistant" data-region="assistant.panel" onKeyDown={(e) => { if (e.key === 'Escape' && !e.defaultPrevented) close() }} className={cn('no-print flex min-w-0 flex-col bg-surface', wide ? 'w-[400px] shrink-0 border-l border-line' : 'fixed inset-0 z-40')}><header className="flex h-11 shrink-0 items-center gap-1 border-b border-line pr-2 pl-4"><h2 className="min-w-0 flex-1 truncate text-sm font-semibold">{list ? 'Conversations' : 'Assistant'}</h2>
    <IconButton data-action="assistant.panel.new" label="New conversation" icon={MessageCirclePlus} onClick={() => go(null)} /><IconButton data-action="assistant.panel.history" label="Conversations" icon={History} aria-pressed={list} onClick={() => setList(!list)} /><IconButton data-action="assistant.panel.page" label="Open as a page" icon={Maximize2} onClick={() => { close(); pages.tab(chat ? `/assistant?chat=${chat}` : '/assistant') }} /><IconButton data-action="assistant.panel.close" label="Close" icon={X} onClick={close} /></header>
    <div className="min-h-0 flex-1">{list ? <Chats at={chat} onOpen={go} /> : <Talk chat={chat} onChat={go} autoFocus />}</div></aside>
}
