'use client'
/** What's on my plate across every board, by when it's due. */
import { InMyWork } from '@/components/onboarding/home'
import { CoverMark } from '@/components/cover/mark'
import { useQuery } from '@tanstack/react-query'
import { CheckCheck, ChevronDown, Plus } from 'lucide-react'
import Link from 'next/link'
import { useMemo, useState } from 'react'
import { api } from '@/lib/api'
import { useCan } from '@/lib/data'
import { options } from '@/lib/boards/cells'
import type { Column, Item } from '@/lib/boards/types'
import { cn, shortDate } from '@/lib/format'
import { Button, Empty, ErrorState, Menu, PageFrame, Pill, SearchInput, Select, Skeleton } from '@/components/ui'
import { BoardProvider } from './context'
import { Finish, useFinish } from './finish'
import { NewTask } from './new-task'
import { ItemDrawer } from './item-panel'

type Work = Item & { board_name: string; status: { column: string; option: string | null } | null; date: string | null; columns?: Column[] }
const NAMES = { overdue: 'Overdue', today: 'Today', this_week: 'This week', next_week: 'Next week', later: 'Later', no_date: 'No date' }, KEYS = Object.keys(NAMES) as (keyof typeof NAMES)[]
type Data = { buckets: Partial<Record<keyof typeof NAMES, Work[]>>; total?: number }
export function MyWork() {
  const can = useCan(), q = useQuery({ queryKey: ['my-work'], queryFn: () => api.get<Data>('/my-work') }), [text, setText] = useState(''), [board, setBoard] = useState<string | null>(null), [shut, setShut] = useState<Set<string>>(new Set()), [open, setOpen] = useState<{ id: string; board: string } | null>(null), { done, set } = useFinish(), [adding, setAdding] = useState(false), add = can('work', true) ? <Button data-action="boards.my-work.add-task" icon={Plus} onClick={() => setAdding(true)}>Add task</Button> : undefined
  const all = useMemo(() => KEYS.flatMap((k) => q.data?.buckets?.[k] ?? []), [q.data]), boards = [...new Map(all.map((w) => [w.board_id, w.board_name]))].map(([value, label]) => ({ value, label })), fits = (w: Work) => (!board || w.board_id === board) && `${w.name} ${w.key}`.toLowerCase().includes(text.toLowerCase())
  return <PageFrame title="My work" actions={<><SearchInput data-action="boards.my-work.search-my-work" value={text} onChange={setText} placeholder="Search my work" className="w-48" />{boards.length > 1 && <Select data-action="boards.my-work.board" aria-label="Board" className="h-7.5 w-44 text-sm" clearable placeholder="All boards" value={board} options={boards} onChange={setBoard} />}{add}</>}>
    <InMyWork text={text} />
    {q.isPending ? <Skeleton className="mx-auto h-96 max-w-4xl" /> : q.error ? <ErrorState error={q.error} retry={() => void q.refetch()} /> : !all.length ? <Empty icon={CheckCheck} title="Nothing assigned to you" body="Tasks appear here when someone puts your name on them, or when you add one yourself." action={add} /> : !all.some(fits) ? <Empty title="Nothing matches" /> :
      <div className="mx-auto grid max-w-4xl grid-cols-[minmax(0,1fr)] gap-5">{KEYS.map((k) => { const l = (q.data.buckets[k] ?? []).filter(fits); if (!l.length) return null; const o = !shut.has(k); return <section key={k} data-item={k}><h2><button data-action="boards.my-work.shut" aria-expanded={o} onClick={() => setShut((s) => { const n = new Set(s); if (!n.delete(k)) n.add(k); return n })} className={cn('flex items-center gap-1.5 pb-1.5 text-base', k === 'overdue' && 'text-danger')}><ChevronDown className={cn('size-4 transition-transform', !o && '-rotate-90')} />{NAMES[k]}<span className="text-xs font-normal text-ink-3">{l.length}</span></button></h2>
        {o && <ul className="card overflow-hidden">{l.map((w) => { const c = w.columns?.[0], cur = c && options(c).find((x) => x.id === w.status?.option); return <li key={w.id} data-item={w.id} className={cn('flex min-h-11 items-center gap-3 border-t border-line pr-4 pl-2.5 first:border-t-0 hover:bg-hover', done.has(w.id) && 'opacity-50')}><Finish w={w} done={done.has(w.id)} set={set} /><button data-action="boards.my-work.open-name" onClick={() => setOpen({ id: w.id, board: w.board_id })} className={cn('min-w-0 flex-1 py-1.5 text-left', done.has(w.id) && 'line-through')}><span className="block truncate text-sm font-medium">{w.name}</span><CoverMark item={w.id} /></button><Link data-action="boards.my-work.open-boards" href={`/boards/${w.board_id}`} className="max-w-36 truncate text-xs text-ink-3 hover:underline max-sm:hidden">{w.board_name}</Link>{w.date && <time dateTime={w.date} className={cn('w-20 shrink-0 text-right text-xs whitespace-nowrap', k === 'overdue' ? 'text-danger' : 'text-ink-2')}>{shortDate(w.date)}</time>}{c && w.status && <Menu align="end" trigger={<button data-action="boards.my-work.status-of" aria-label={`Status of ${w.name}: ${cur?.label ?? 'not set'}`} className="min-w-24 rounded text-right"><Pill color={cur?.color}>{cur?.label ?? 'Set status'}</Pill></button>} items={options(c).map((x) => ({ act: 'boards.my-work.option', label: x.label, checked: x.id === cur?.id, onSelect: () => void set(w, x.id) }))} />}</li> })}</ul>}</section> })}</div>}
    {adding && <NewTask open path="/my-work" onClose={() => setAdding(false)} />}
    {open && <BoardProvider id={open.board} openItem={(i) => setOpen((o) => (i && o ? { ...o, id: i } : null))} fallback={<span />}><ItemDrawer id={open.id} onClose={() => { setOpen(null); void q.refetch() }} /></BoardProvider>}</PageFrame>
}
