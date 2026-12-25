'use client'
import { Star } from 'lucide-react'
import { useList, useResource, useRemove, useSave } from '@/lib/data'
import { cn } from '@/lib/format'
import { IconButton } from '@/components/ui'
export function FavouriteButton({ type, id, label, url }: { type: string; id: string; label: string; url: string }) {
  const own = !!useResource('favorites')?.can_write, list = useList('favorites', { limit: 200 }, own), save = useSave('favorites'), del = useRemove('favorites'); const mine = list.data?.data.find((f) => f.object_type === type && f.object_id === id)
  if (!own) return null
  return <IconButton data-action="favourite.remove-from-favourites" label={mine ? 'Remove from favourites' : 'Add to favourites'} aria-pressed={!!mine} disabled={save.isPending || del.isPending || list.isPending} onClick={() => (mine ? del.mutate(mine.id) : save.mutate({ object_type: type, object_id: id, label, url }))}><Star className={cn(mine && 'fill-signal text-signal')} /></IconButton>
}
