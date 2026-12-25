'use client'
import { ChevronDown, FileInput, FolderPlus, Plus } from 'lucide-react'
import { useRouter } from 'next/navigation'
import { HUES } from '@/lib/format'
import { Button, Menu } from '@/components/ui'
import { useBoard } from './context'
import { useSchemaActions } from './schema'
/** One button for adding, in the same place in every view. The new item opens at once, ready for its name. */
export function NewItem() {
  const { act, can, board, boardId, groups, openItem, shared } = useBoard(), schema = useSchemaActions(), router = useRouter(); if (!can.items || shared) return null
  const add = async (group?: string) => { const made = await act.create({ name: `New ${board.item_name.toLowerCase()}`, group_id: group ?? groups[0]?.id ?? null }); if (made) openItem(made.id) }
  return <span className="mr-1 flex"><Button data-action="boards.new-item" variant="primary" icon={Plus} className="rounded-r-none" onClick={() => void add()}>New {board.item_name.toLowerCase()}</Button><Menu trigger={<Button data-action="boards.new-item.more" variant="primary" size="icon" className="ml-px w-6 rounded-l-none" aria-label="More to add" icon={ChevronDown} />} items={[groups.length > 1 && { act: 'boards.new-item.in-group', label: 'In group', icon: Plus, items: groups.map((g) => ({ act: 'boards.new-item.group', label: g.name, onSelect: () => void add(g.id) })) }, can.structure && { act: 'boards.new-item.new-group', label: 'New group', icon: FolderPlus, onSelect: () => void schema.addGroup({ name: 'New group', color: HUES[groups.length % HUES.length], position: (groups[0]?.position ?? 1024) - 512 }) }, { act: 'boards.new-item.import', label: 'Import items', icon: FileInput, onSelect: () => router.push(`/import?board=${boardId}`) }]} /></span>
}
