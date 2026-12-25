'use client'
import { usePlace } from '@/lib/panes'
import { NoAccess } from './access'
import { useQuery } from '@tanstack/react-query'
import { useRouter } from 'next/navigation'
import { useCallback, useEffect } from 'react'
import { api } from '@/lib/api'
import { addLabels } from '@/lib/boards/overlay'
import type { Item } from '@/lib/boards/types'
import { ErrorState, Skeleton } from '@/components/ui'
import { BoardProvider } from './context'
import { ItemPanel } from './item-panel'
/** An item on its own page. Only the id is known, so the item says which board to load around it. */
export function ItemPage({ id }: { id: string }) {
  const place = usePlace(), router = useRouter(), q = useQuery({ queryKey: ['item', id], queryFn: () => api.get<Item>(`/items/${id}`).then((i) => { addLabels(i.labels); return i }) }), board = q.data?.board_id, open = useCallback((i: string | null) => { if (i) router.push(`/items/${i}`) }, [router]); useEffect(() => { if (q.data && place.id === 'main') document.title = `${q.data.name} · Keystead` }, [q.data, place])
  if (q.error && !q.data) return <NoAccess error={q.error} kind="item" id={id} retry={() => void q.refetch()} />; if (!board) return <div className="grid gap-3 p-6"><Skeleton className="h-8 w-1/2" /><Skeleton className="h-[60vh]" /></div>
  return <BoardProvider id={board} openItem={open}><ItemPanel page id={id} onClose={() => router.push(`/boards/${board}`)} /></BoardProvider>
}
