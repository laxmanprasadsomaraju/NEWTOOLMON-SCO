'use client'
import { useQuery } from '@tanstack/react-query'
import { Sparkles } from 'lucide-react'
import { Command } from 'cmdk'
import { Dialog as RDialog } from 'radix-ui'
import { useRouter } from 'next/navigation'
import { useDeferredValue, useEffect, useRef, useState } from 'react'
import { api, qs } from '@/lib/api'
import { openAssistant } from '@/lib/assistant'
import { useCan, useMe, useSchema, type Resource } from '@/lib/data'
import { human } from '@/lib/format'
import { Icon } from '@/components/icon'
import { RecordDialog } from '@/components/records'
import { NewBoardDialog } from '@/components/boards/new-board'
import { FOOT, NAV, shows } from './nav'
import { usePanes } from '@/lib/panes'
import { useOpen } from './panes'
import { iconFor } from './routes'
import { useAssistant } from '@/components/assistant/talk'
export type Hit = { type: string; id: string; title: string; subtitle?: string; url: string }
const CREATE = ['companies', 'contacts', 'deals', 'projects', 'documents', 'expenses', 'time_entries', 'goals', 'docs', 'dashboards', 'workspaces', 'folders']
/** ⌘K: jump anywhere, search everything, create anything. */
export function CommandPalette() {
  const [open, setOpen] = useState(false); const [how, setHow] = useState<'tab' | 'beside'>('tab'), opens = useOpen(), mod = useRef<'tab' | 'beside' | null>(null), tabs = usePanes((s) => s.tabs), recent = usePanes((s) => s.recent), front = usePanes((s) => s.active); const [creating, setCreating] = useState(false); const [q, setQ] = useState(''); const dq = useDeferredValue(q.trim()); const router = useRouter(); const can = useCan(); const { data } = useSchema(); const [form, setForm] = useState<Resource | null>(null); const [board, setBoard] = useState(false)
  useEffect(() => { const key = (e: KeyboardEvent) => { if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); setCreating(false); setHow('tab'); setOpen((o) => !o) } }; const ev = (e: Event) => { const d = (e as CustomEvent).detail; setCreating(d === 'create'); setHow(d === 'beside' ? 'beside' : 'tab'); setOpen(true) }; addEventListener('keydown', key); addEventListener('ks:palette', ev); return () => { removeEventListener('keydown', key); removeEventListener('ks:palette', ev) } }, [])
  useEffect(() => { if (!open) setQ('') }, [open]); const helper = useAssistant(useMe().data?.role !== 'guest').data?.ready
  const hits = useQuery({ queryKey: ['search', dq], queryFn: () => api.get<{ results: Hit[] }>(`/search${qs({ q: dq })}`), enabled: open && !creating && dq.length > 1 })
  const go = (u: string, title?: string) => { setOpen(false); const w = mod.current ?? how; mod.current = null; if (w === 'beside') opens.beside(u, title); else if (tabs.some((t) => t.href === u)) router.push(u); else opens.tab(u) }; const row = 'flex h-9 cursor-default items-center gap-2.5 rounded-md px-2.5 text-sm data-[selected=true]:bg-hover [&_svg]:size-4 [&_svg]:text-ink-3'
  const group = '[&_[cmdk-group-heading]]:px-2.5 [&_[cmdk-group-heading]]:pt-2 [&_[cmdk-group-heading]]:pb-1 [&_[cmdk-group-heading]]:text-xs [&_[cmdk-group-heading]]:text-ink-3'
  const creatable = (data?.resources ?? []).filter((r) => CREATE.includes(r.key) && r.can_write)
  const here = tabs.find((t) => t.id === front)?.href, seen = recent.filter((r) => r.href !== here).slice(0, 7)
  return <><RDialog.Root open={open} onOpenChange={setOpen}><RDialog.Portal><RDialog.Overlay className="fixed inset-0 z-50 bg-black/35 animate-in" /><RDialog.Content aria-describedby={undefined} className="fixed top-[14vh] left-1/2 z-50 w-[min(600px,calc(100vw-24px))] -translate-x-1/2 overflow-hidden rounded-xl border border-line bg-raised shadow-2 animate-in"><RDialog.Title className="sr-only">{creating ? 'Create' : 'Search'}</RDialog.Title>
    <Command loop onKeyDownCapture={(e) => { mod.current = e.key === 'Enter' && e.shiftKey ? 'beside' : null }} onPointerDownCapture={(e) => { mod.current = e.shiftKey ? 'beside' : null }}><Command.Input data-action="palette.search" value={q} onValueChange={setQ} placeholder={creating ? 'What do you want to create?' : how === 'beside' ? 'Show what beside this page?' : 'Search or jump to…'} className="h-12 w-full border-b border-line bg-transparent px-4 text-lg outline-none placeholder:text-ink-3" />
      <Command.List className="max-h-[52vh] overflow-y-auto p-1.5"><Command.Empty className="py-8 text-center text-sm text-ink-3">{hits.isFetching ? 'Searching…' : 'Nothing found'}</Command.Empty>
        {!!hits.data?.results.length && <Command.Group heading="Results" className={group}>{hits.data.results.map((h) => <Command.Item data-action="palette.result" data-value={h.id} key={`${h.type}${h.id}`} data-item={`${h.type}${h.id}`} value={`${h.title} ${h.id}`} keywords={[dq]} onSelect={() => go(h.url, h.title)} className={row}><Icon name={data?.resources.find((r) => r.singular === h.type)?.icon ?? ({ item: 'square-check', board: 'table', file: 'paperclip' } as Record<string, string>)[h.type]} /><span className="truncate">{h.title}</span><span className="ml-auto max-w-48 truncate text-xs text-ink-3">{h.subtitle ?? human(h.type)}</span></Command.Item>)}</Command.Group>}
        {!creating && helper && <Command.Group heading="Assistant" forceMount className={group}><Command.Item data-action="palette.ask" value="ask the assistant" keywords={q ? [q] : []} forceMount onSelect={() => { setOpen(false); openAssistant(q.trim() || undefined) }} className={row}><Sparkles /><span className="truncate">{q.trim() ? `Ask: ${q.trim()}` : 'Ask the assistant'}</span></Command.Item></Command.Group>}
        {!creating && !q && seen.length > 0 && <Command.Group heading="Recent" className={group}>{seen.map((r) => { const I = iconFor(r.href); return <Command.Item data-action="palette.recent" data-value={r.href} key={r.href} data-item={r.href} value={`recent ${r.title} ${r.href}`} onSelect={() => go(r.href, r.title)} className={row}><I /><span className="truncate">{r.title}</span>{tabs.some((t) => t.href === r.href) && <span className="ml-auto text-xs text-ink-3">Open</span>}</Command.Item> })}</Command.Group>}
        {(creating || q) && <Command.Group heading="Create" className={group}>{can('work', true) && <Command.Item data-action="palette.create" data-value="boards" value="create new board" onSelect={() => { setOpen(false); setBoard(true) }} className={row}><Icon name="table" />New board</Command.Item>}{creatable.map((r) => <Command.Item data-action="palette.create-record" data-value={r.key} key={r.key} data-item={r.key} value={`create new ${human(r.singular)}`} onSelect={() => { setOpen(false); setForm(r) }} className={row}><Icon name={r.icon} />New {human(r.singular).toLowerCase()}</Command.Item>)}</Command.Group>}
        {!creating && <Command.Group heading="Go to" className={group}>{[...NAV.flatMap((s) => s.links), ...FOOT].filter((l) => shows(l, can)).map((l) => <Command.Item data-action="palette.go" data-value={l.href} key={l.href} data-item={l.href} value={`go ${l.label}`} keywords={l.keywords?.split(' ')} onSelect={() => go(l.href, l.label)} className={row}><l.icon />{l.label}</Command.Item>)}</Command.Group>}
      </Command.List>{!creating && <p className="flex gap-4 border-t border-line px-4 py-2 text-xs text-ink-3 max-md:hidden"><span><kbd className="font-mono">Enter</kbd> {how === 'beside' ? 'opens beside' : 'opens a tab'}</span>{how !== 'beside' && <span><kbd className="font-mono">Shift Enter</kbd> opens beside this page</span>}</p>}</Command></RDialog.Content></RDialog.Portal></RDialog.Root>
    {form && <RecordDialog resource={form.key} open onOpenChange={(v) => !v && setForm(null)} onSaved={(r) => { const u = ({ companies: `/companies/${r.id}`, projects: `/projects/${r.id}`, documents: `/documents/${r.id}`, docs: r.kind === 'canvas' ? `/canvas/${r.id}` : `/docs/${r.id}`, dashboards: `/dashboards/${r.id}` } as Record<string, string>)[form.key]; if (u) opens.tab(u) }} />}
    <NewBoardDialog open={board} onOpenChange={setBoard} /></>
}
