'use client'
import { useQuery } from '@tanstack/react-query'
import { Sparkles } from 'lucide-react'
import { Command } from 'cmdk'
import { Dialog as RDialog } from 'radix-ui'
import dynamic from 'next/dynamic'
import { usePathname, useRouter } from 'next/navigation'
import { useDeferredValue, useEffect, useRef, useState } from 'react'
import { api, qs } from '@/lib/api'
import { openAssistant } from '@/lib/assistant'
import { useCan, useMe, useSchema, type Module, type Resource } from '@/lib/data'
import { human } from '@/lib/format'
import { Icon } from '@/components/icon'
import { RecordDialog } from '@/components/records'
import { NewBoardDialog } from '@/components/boards/new-board'
import { placeFor, placeName, useAddTask, usePlaces } from '@/components/boards/new-task'
import type { Make } from './make'
import { FOOT, NAV, shows } from './nav'
import { usePanes } from '@/lib/panes'
import { useOpen } from './panes'
import { iconFor } from './routes'
import { useAssistant } from '@/components/assistant/talk'
export type Hit = { type: string; id: string; title: string; subtitle?: string; url: string }
const Making = dynamic(() => import('./make').then((m) => m.Making))
/** What people make every day comes first, what sets the place up comes last. `needs` is what they have to be allowed to change; the others are record types. */
const DAILY: { make: Make; label: string; icon: string; needs: Module; words?: string }[] = [
  { make: 'task', label: 'New task', icon: 'square-check', needs: 'work', words: 'todo to do item' }, { make: 'time', label: 'Log time', icon: 'timer', needs: 'time', words: 'new time entry hours timesheet' }, { make: 'meeting', label: 'New meeting', icon: 'calendar-days', needs: 'crm', words: 'appointment call calendar' }]
const REST: ({ make: Make; label: string; icon: string; needs: Module; words?: string } | string)[] = ['expenses', { make: 'off', label: 'Request time off', icon: 'tree-palm', needs: 'time', words: 'holiday vacation sick leave' }, 'deals', 'companies', 'contacts',
  { make: 'project', label: 'New project', icon: 'briefcase', needs: 'projects' }, { make: 'quote', label: 'New quote', icon: 'file-pen', needs: 'finance', words: 'offer proposal estimate document' }, { make: 'invoice', label: 'New invoice', icon: 'receipt', needs: 'finance', words: 'bill client document' }, { make: 'bill', label: 'New supplier bill', icon: 'receipt', needs: 'finance', words: 'purchase cost document' }, 'docs', 'boards', 'dashboards', 'goals', 'folders', 'workspaces']
/** ⌘K: jump anywhere, search everything, create anything. */
export function CommandPalette() {
  const [open, setOpen] = useState(false); const [how, setHow] = useState<'tab' | 'beside'>('tab'), opens = useOpen(), mod = useRef<'tab' | 'beside' | null>(null), tabs = usePanes((s) => s.tabs), recent = usePanes((s) => s.recent), front = usePanes((s) => s.active); const [creating, setCreating] = useState(false); const [q, setQ] = useState(''); const dq = useDeferredValue(q.trim()); const router = useRouter(); const can = useCan(); const { data } = useSchema(); const [form, setForm] = useState<Resource | null>(null); const [board, setBoard] = useState(false)
  useEffect(() => { const key = (e: KeyboardEvent) => { if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); setCreating(false); setHow('tab'); setOpen((o) => !o) } }; const ev = (e: Event) => { const d = (e as CustomEvent).detail; setCreating(d === 'create'); setHow(d === 'beside' ? 'beside' : 'tab'); setOpen(true) }; addEventListener('keydown', key); addEventListener('ks:palette', ev); return () => { removeEventListener('keydown', key); removeEventListener('ks:palette', ev) } }, [])
  useEffect(() => { if (!open) setQ('') }, [open]); const helper = useAssistant(useMe().data?.role !== 'guest').data?.ready
  const hits = useQuery({ queryKey: ['search', dq], queryFn: () => api.get<{ results: Hit[] }>(`/search${qs({ q: dq })}`), enabled: open && !creating && dq.length > 1 })
  const go = (u: string, title?: string) => { setOpen(false); const w = mod.current ?? how; mod.current = null; if (w === 'beside') opens.beside(u, title); else if (tabs.some((t) => t.href === u)) router.push(u); else opens.tab(u) }; const row = 'flex h-9 cursor-default items-center gap-2.5 rounded-md px-2.5 text-sm data-[selected=true]:bg-hover [&_svg]:size-4 [&_svg]:text-ink-3'
  const group = '[&_[cmdk-group-heading]]:px-2.5 [&_[cmdk-group-heading]]:pt-2 [&_[cmdk-group-heading]]:pb-1 [&_[cmdk-group-heading]]:text-xs [&_[cmdk-group-heading]]:text-ink-3'
  const path = usePathname(), text = q.trim(), [making, setMaking] = useState<{ what: Make; name?: string } | null>(null), places = usePlaces(open && can('work', true)), add = useAddTask(), there = placeFor(places.data ?? [], path), start = (what: Make, name?: string) => { setOpen(false); setMaking({ what, name }) }
  const asTask = text.length > 1 && can('work', true) && !(places.data && !places.data.length)
  // One line is enough when it is clear where it goes; otherwise the window asks.
  const quick = () => { if (!there) return start('task', text); setOpen(false); add.mutate({ name: text, board_id: there.board_id }, { onError: () => start('task', text) }) }
  const made = [...DAILY, ...REST].map((x) => { if (typeof x !== 'string') return can(x.needs, true) && (x.make !== 'off' || can('resourcing')) ? { key: x.make as string, label: x.label, icon: x.icon, words: x.words, id: 'palette.make', go: () => start(x.make) } : null
    if (x === 'boards') return can('work', true) ? { key: x, label: 'New board', icon: 'table', words: undefined, id: 'palette.create', go: () => { setOpen(false); setBoard(true) } } : null
    const r = data?.resources.find((y) => y.key === x && y.can_write); return r ? { key: x, label: `New ${human(r.singular).toLowerCase()}`, icon: r.icon, words: undefined, id: 'palette.create-record', go: () => { setOpen(false); setForm(r) } } : null }).filter((x) => x !== null)
  const here = tabs.find((t) => t.id === front)?.href, seen = recent.filter((r) => r.href !== here).slice(0, 7)
  return <><RDialog.Root open={open} onOpenChange={setOpen}><RDialog.Portal><RDialog.Overlay className="fixed inset-0 z-50 bg-black/35 animate-in" /><RDialog.Content aria-describedby={undefined} className="fixed top-[14vh] left-1/2 z-50 w-[min(600px,calc(100vw-24px))] -translate-x-1/2 overflow-hidden rounded-xl border border-line bg-raised shadow-2 animate-in"><RDialog.Title className="sr-only">{creating ? 'Create' : 'Search'}</RDialog.Title>
    <Command loop onKeyDownCapture={(e) => { mod.current = e.key === 'Enter' && e.shiftKey ? 'beside' : null }} onPointerDownCapture={(e) => { mod.current = e.shiftKey ? 'beside' : null }}><Command.Input data-action="palette.search" value={q} onValueChange={setQ} placeholder={creating ? 'Create what? Or type a task and press Enter' : how === 'beside' ? 'Show what beside this page?' : 'Search or jump to…'} className="h-12 w-full border-b border-line bg-transparent px-4 text-lg outline-none placeholder:text-ink-3" />
      <Command.List className="max-h-[52vh] overflow-y-auto p-1.5">{!asTask && <Command.Empty className="py-8 text-center text-sm text-ink-3">{hits.isFetching ? 'Searching…' : 'Nothing found'}</Command.Empty>}
        {!!hits.data?.results.length && <Command.Group heading="Results" className={group}>{hits.data.results.map((h) => <Command.Item data-action="palette.result" data-value={h.id} key={`${h.type}${h.id}`} data-item={`${h.type}${h.id}`} value={`${h.title} ${h.id}`} keywords={[dq]} onSelect={() => go(h.url, h.title)} className={row}><Icon name={data?.resources.find((r) => r.singular === h.type)?.icon ?? ({ item: 'square-check', board: 'table', file: 'paperclip' } as Record<string, string>)[h.type]} /><span className="truncate">{h.title}</span><span className="ml-auto max-w-48 truncate text-xs text-ink-3">{h.subtitle ?? human(h.type)}</span></Command.Item>)}</Command.Group>}
        {!creating && helper && <Command.Group heading="Assistant" forceMount className={group}><Command.Item data-action="palette.ask" value="ask the assistant" keywords={q ? [q] : []} forceMount onSelect={() => { setOpen(false); openAssistant(q.trim() || undefined) }} className={row}><Sparkles /><span className="truncate">{q.trim() ? `Ask: ${q.trim()}` : 'Ask the assistant'}</span></Command.Item></Command.Group>}
        {!creating && !q && seen.length > 0 && <Command.Group heading="Recent" className={group}>{seen.map((r) => { const I = iconFor(r.href); return <Command.Item data-action="palette.recent" data-value={r.href} key={r.href} data-item={r.href} value={`recent ${r.title} ${r.href}`} onSelect={() => go(r.href, r.title)} className={row}><I /><span className="truncate">{r.title}</span>{tabs.some((t) => t.href === r.href) && <span className="ml-auto text-xs text-ink-3">Open</span>}</Command.Item> })}</Command.Group>}
        {(creating || q) && <Command.Group heading="Create" className={group}>{made.map((m) => m.id === 'palette.make' ? <Command.Item data-action="palette.make" data-value={m.key} key={m.key} data-item={m.key} value={`create ${m.label}`} keywords={['new', ...(m.words?.split(' ') ?? [])]} onSelect={m.go} className={row}><Icon name={m.icon} />{m.label}</Command.Item> : m.id === 'palette.create' ? <Command.Item data-action="palette.create" data-value="boards" key={m.key} data-item={m.key} value="create new board" onSelect={m.go} className={row}><Icon name={m.icon} />{m.label}</Command.Item> : <Command.Item data-action="palette.create-record" data-value={m.key} key={m.key} data-item={m.key} value={`create ${m.label}`} onSelect={m.go} className={row}><Icon name={m.icon} />{m.label}</Command.Item>)}</Command.Group>}
        {asTask && <Command.Group heading="Task" forceMount className={group}><Command.Item data-action="palette.quick-task" value="add this as a task" forceMount onSelect={quick} className={row}><Icon name="square-check" /><span className="truncate">Add task: {text}</span>{there && <span className="ml-auto max-w-48 truncate text-xs text-ink-3">{placeName(there, places.data)}</span>}</Command.Item></Command.Group>}
        {!creating && <Command.Group heading="Go to" className={group}>{[...NAV.flatMap((s) => s.links), ...FOOT].filter((l) => shows(l, can)).map((l) => <Command.Item data-action="palette.go" data-value={l.href} key={l.href} data-item={l.href} value={`go ${l.label}`} keywords={l.keywords?.split(' ')} onSelect={() => go(l.href, l.label)} className={row}><l.icon />{l.label}</Command.Item>)}</Command.Group>}
      </Command.List>{!creating && <p className="flex gap-4 border-t border-line px-4 py-2 text-xs text-ink-3 max-md:hidden"><span><kbd className="font-mono">Enter</kbd> {how === 'beside' ? 'opens beside' : 'opens a tab'}</span>{how !== 'beside' && <span><kbd className="font-mono">Shift Enter</kbd> opens beside this page</span>}</p>}</Command></RDialog.Content></RDialog.Portal></RDialog.Root>
    {form && <RecordDialog resource={form.key} open onOpenChange={(v) => !v && setForm(null)} onSaved={(r) => { const u = ({ companies: `/companies/${r.id}`, docs: r.kind === 'canvas' ? `/canvas/${r.id}` : `/docs/${r.id}`, dashboards: `/dashboards/${r.id}` } as Record<string, string>)[form.key]; if (u) opens.tab(u) }} />}
    {making && <Making what={making.what} name={making.name} onClose={() => setMaking(null)} />}
    <NewBoardDialog open={board} onOpenChange={setBoard} /></>
}
