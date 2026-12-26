'use client'
import { History, MessageCirclePlus, Sparkles } from 'lucide-react'
import { useRouter, useSearchParams } from 'next/navigation'
import { useState } from 'react'
import { useMe } from '@/lib/data'
import { cn } from '@/lib/format'
import { Button, Empty, PageFrame } from '@/components/ui'
import { Chats } from './chats'
import { Talk } from './talk'

export function AssistantPage() {
  const chat = useSearchParams().get('chat'), router = useRouter(), [list, setList] = useState(false), guest = useMe().data?.role === 'guest', go = (id: string | null) => { setList(false); router.replace(id ? `/assistant?chat=${id}` : '/assistant') }
  if (guest) return <PageFrame title="Assistant" icon={Sparkles}><Empty title="The assistant is for people of this organisation" /></PageFrame>
  return <PageFrame flush title="Assistant" icon={Sparkles} actions={<><Button data-action="assistant.page.history" icon={History} className="lg:hidden" aria-pressed={list} onClick={() => setList(!list)}>Conversations</Button><Button data-action="assistant.page.new" icon={MessageCirclePlus} onClick={() => go(null)}>New conversation</Button></>}>
    <div className="flex h-full min-h-0"><div className={cn('min-h-0 shrink-0 border-r border-line lg:block lg:w-72', list ? 'w-full border-r-0' : 'hidden')}><Chats at={chat} onOpen={go} /></div><div className={cn('min-h-0 min-w-0 flex-1', list && 'max-lg:hidden')}><Talk chat={chat} onChat={go} autoFocus /></div></div></PageFrame>
}
