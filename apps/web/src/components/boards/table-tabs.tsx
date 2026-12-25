'use client'
/** Tables that belong together. A database is a folder of tables: they stand as tabs under the page, and Schema draws them all at once. */
import { Database, Plus, Table2 } from 'lucide-react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/lib/api'
import { useAction, useCan, useList } from '@/lib/data'
import { cn } from '@/lib/format'
import { useModelWrite, useOntology } from '@/lib/model'
import { slugOf } from '@/lib/ontology'
import { Designer } from '@/components/ontology/designer'
import { TypePanel } from '@/components/ontology/type-panel'
import { ModelPicker } from '@/components/ontology/models'
import { SidePanel } from '@/components/side-panel'
import { useBoards } from '@/components/shell'
import { Icon } from '@/components/icon'
import { Button, ErrorState, Input, OptionList, Popover, Skeleton } from '@/components/ui'
import { useBoard } from './context'

type Lite = { id: string; name: string; icon: string; color: string; folder_id?: string | null; workspace_id: string; object_type_id?: string | null; archived_at?: string | null; position?: number }
/** The tables of the database the open one is in, itself included, and those that could join. */
function useDatabase() {
  const { board, boardId } = useBoard(), all = (useBoards().data ?? []) as unknown as Lite[], tables = all.filter((b) => b.object_type_id && !b.archived_at), folder = board.folder_id
  const mine = folder ? tables.filter((b) => b.folder_id === folder || b.id === boardId) : [{ ...(board as unknown as Lite), id: boardId }]
  return { mine, others: tables.filter((b) => b.id !== boardId && b.workspace_id === board.workspace_id && !mine.some((m) => m.id === b.id)) }
}
export function TableTabs() {
  const { board, boardId } = useBoard(), { mine } = useDatabase(), folders = useList('folders', { limit: 1000 }, !!board.folder_id), edit = useCan()('ontology', true), name = folders.data?.data.find((f) => f.id === board.folder_id)?.name
  useEffect(() => { document.getElementById(`table-${boardId}`)?.scrollIntoView({ block: 'nearest', inline: 'nearest' }) }, [boardId, mine.length])
  if (!board.object_type_id || (mine.length < 2 && !edit)) return null
  return <nav aria-label="Tables of this database" className="no-print flex h-10 shrink-0 items-center gap-1 border-t border-line px-2 sm:px-4">{name && <span className="mr-1 flex max-w-40 items-center gap-1.5 text-xs text-ink-3 max-sm:hidden" title={`Database ${name}`}><Database className="size-3.5 shrink-0" /><span className="truncate">{name}</span></span>}
    <div className="flex min-w-0 gap-0.5 overflow-x-auto [scrollbar-width:none]">{mine.map((b) => <Link key={b.id} id={`table-${b.id}`} href={`/boards/${b.id}`} scroll={false} data-action="boards.table-tabs.open" data-item={b.id} aria-current={b.id === boardId ? 'page' : undefined} className={cn('flex h-7 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-sm text-ink-2 hover:bg-hover hover:text-ink', b.id === boardId && 'bg-sunken font-medium text-ink')}><Icon name={b.icon} className="size-3.5" /><span className="max-w-40 truncate">{b.name}</span></Link>)}</div>
    {edit && <AddTable />}</nav>
}
/** A first guess at the word for one of them; whoever makes the table can write another. */
const oneOf = (s: string) => /[^aeiou]ies$/i.test(s) ? `${s.slice(0, -3)}y` : /(ss|sh|ch|x)es$/i.test(s) ? s.slice(0, -2) : /[^s]s$/i.test(s) ? s.slice(0, -1) : s
/** A new table by name, or one that is there already and joins this database. */
function AddTable() {
  const { board, boardId } = useBoard(), { others } = useDatabase(), all = useOntology().data, router = useRouter(), write = useModelWrite(), [open, setOpen] = useState(false), [name, setName] = useState(''), [own, setOwn] = useState<string | null>(null), one = own ?? oneOf(name.trim())
  const join = useAction(async (id: string) => { let f = board.folder_id; if (!f) { f = (await api.post<{ id: string }>('/r/folders', { name: board.name, workspace_id: board.workspace_id })).id; await api.patch(`/boards/${boardId}`, { folder_id: f }) } await api.patch(`/boards/${id}`, { folder_id: f }) }, ['boards', 'board', 'folders'])
  const make = () => { const n = name.trim(), base = slugOf(n) || 'table'; if (!n) return; let key = base; for (let i = 2; all?.objects.some((o) => o.key === key); i++) key = `${base}_${i}`
    write.mutate({ document: { types: [{ key, name: one.trim() || n, plural: n }] }, beside: boardId }, { onSuccess: (r) => { setOpen(false); setName(''); setOwn(null); const b = r.boards[0]; if (b?.id) router.push(`/boards/${b.id}`) }, onError: (e) => toast.error(e.message) }) }
  return <Popover open={open} onOpenChange={setOpen} className="w-72 p-3" trigger={<Button data-action="boards.table-tabs.add" variant="ghost" size="icon" icon={Plus} aria-label="Add a table" title="Add a table" />}><form className="grid gap-2" onSubmit={(e) => { e.preventDefault(); make() }}><label htmlFor="new-table" className="text-sm font-medium">New table</label><Input data-action="boards.table-tabs.name" id="new-table" autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="Suppliers" />{name.trim() && <><label htmlFor="new-table-one" className="text-sm font-medium">One of them is called</label><Input data-action="boards.table-tabs.one" id="new-table-one" value={one} onChange={(e) => setOwn(e.target.value)} /></>}<Button data-action="boards.table-tabs.create" type="submit" variant="primary" disabled={!name.trim() || !all} loading={write.isPending}>Create table</Button></form>
    {others.length > 0 && <div className="mt-3 border-t border-line pt-3"><p className="pb-1 text-sm font-medium">Or bring one in</p><OptionList data-action="boards.table-tabs.join" search value={[]} options={others.map((b) => ({ value: b.id, label: b.name, icon: <Table2 className="size-3.5 text-ink-3" /> }))} onPick={(id) => join.mutate(id, { onSuccess: () => setOpen(false) })} /></div>}</Popover>
}
/** Every table of this database on one canvas, to be changed right there. */
export function DatabaseSchema() {
  const { mine } = useDatabase(), q = useOntology(), all = q.data, [pick, setPick] = useState<string | null>(null), [models, setModels] = useState(false), ids = new Set(mine.map((b) => b.object_type_id)), chosen = all?.objects.find((o) => o.key === pick)
  return <div className="h-full min-h-0 p-3 sm:px-5">{q.error ? <ErrorState error={q.error} retry={() => q.refetch()} /> : !all ? <Skeleton className="h-full" /> : <Designer all={all} only={all.objects.filter((o) => ids.has(o.id)).map((o) => o.key)} onStart={() => setModels(true)} onPick={setPick} />}{chosen && all && <SidePanel title={chosen.name} onClose={() => setPick(null)}><TypePanel type={chosen} all={all} onPick={setPick} /></SidePanel>}{models && <ModelPicker onClose={() => setModels(false)} />}</div>
}
