'use client'
/** One view: its toolbar and its content, over one shared query. */
import { inFront, usePlace } from '@/lib/panes'
import { useEffect, useRef, useState, type ReactNode } from 'react'
import dynamic from 'next/dynamic'
import type { View } from '@/lib/boards/types'
import { ErrorState, Select, Skeleton } from '@/components/ui'
import { ActivityFeed } from './activity'
import { MAX_ITEMS, useBoard, useItems } from './context'
import { useSprints } from './sprints'
import { Table } from './table'
import { Toolbar } from './toolbar'
import { useViewState, type ViewState } from './view-state'
import { Cards, CardsTools, DocView, EmbedView, FilesView, ListView, TeamTools, TeamView } from './simple-views'
import { num } from '@/lib/format'

const load = () => <div className="px-6"><Skeleton className="h-80" /></div>
const Kanban = dynamic(() => import('./kanban').then((m) => m.Kanban), { loading: load }), KanbanTools = dynamic(() => import('./kanban').then((m) => m.KanbanTools)), CalendarView = dynamic(() => import('./calendar').then((m) => m.CalendarView), { loading: load }), DateTools = dynamic(() => import('./calendar').then((m) => m.DateTools)), Timeline = dynamic(() => import('./timeline').then((m) => m.Timeline), { loading: load }), TimelineTools = dynamic(() => import('./timeline').then((m) => m.TimelineTools)), Gantt = dynamic(() => import('./gantt').then((m) => m.Gantt), { loading: load }), GanttTools = dynamic(() => import('./gantt').then((m) => m.GanttTools)), Workload = dynamic(() => import('./workload').then((m) => m.Workload), { loading: load }), WorkloadTools = dynamic(() => import('./workload').then((m) => m.WorkloadTools)), ChartView = dynamic(() => import('./chart-view').then((m) => m.ChartView), { loading: load }), ChartTools = dynamic(() => import('./chart-view').then((m) => m.ChartTools)), MapView = dynamic(() => import('./map-view').then((m) => m.MapView), { loading: load }), MapTools = dynamic(() => import('./map-view').then((m) => m.MapTools)), MindMap = dynamic(() => import('./mindmap-view').then((m) => m.MindMap), { loading: load }), FormView = dynamic(() => import('./form-view').then((m) => m.FormView), { loading: load })

function SprintPick({ v }: { v: ViewState }) { const { boardId } = useBoard(), l = (useSprints(boardId).data?.data ?? []).filter((s) => s.state !== 'completed' || s.id === v.sprint); return l.length ? <Select data-action="boards.view-body.sprint" aria-label="Sprint" className="h-7.5 w-36 text-sm" value={v.sprint ?? ''} options={[{ value: '', label: 'All sprints' }, ...l.map((s) => ({ value: s.id, label: s.name }))]} onChange={(x) => v.setSprint(x || null)} /> : null }
export const ALONE = new Set(['form', 'activity', 'embed', 'doc'])
export function ViewBodyHost({ view, onView }: { view: View; onView?: (id: string) => void }) {
  const place = usePlace(), b = useBoard(), v = useViewState(view), t = view.type, alone = ALONE.has(t), q = useItems(v.query, !alone), [critical, setCritical] = useState(false), search = useRef<HTMLDivElement>(null), by = v.s.group_by ? b.columns.find((c) => c.key === v.s.group_by) : undefined
  // "/" and ⌘F go to the board's own search, which looks through every item and not only the rows on screen.
  useEffect(() => { const f = (e: KeyboardEvent) => { const el = e.target as HTMLElement, typing = el.closest?.('input,textarea,[contenteditable=true],[role=dialog]'); if (inFront(place) && !typing && ((e.key === '/' && !e.metaKey && !e.ctrlKey) || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'f'))) { const i = search.current?.querySelector('input'); if (i) { e.preventDefault(); i.focus(); i.select() } } }; window.addEventListener('keydown', f); return () => window.removeEventListener('keydown', f) }, [place])
  const p = { v, items: q.items, by }, start = !b.shared && b.board.settings.sprints_enabled ? <SprintPick v={v} /> : null
  const tools = (): ReactNode => { switch (t) { case 'kanban': return <KanbanTools v={v} />; case 'calendar': return <DateTools v={v} />; case 'timeline': return <TimelineTools v={v} />; case 'gantt': return <GanttTools v={v} critical={critical} setCritical={setCritical} />; case 'workload': return <WorkloadTools v={v} />; case 'chart': return <ChartTools v={v} />; case 'cards': return <CardsTools v={v} />; case 'team': return <TeamTools v={v} />; case 'map': return <MapTools v={v} />; default: return null } }
  const body = (): ReactNode => { switch (t) { case 'table': return <Table {...p} />; case 'kanban': return <Kanban {...p} />; case 'calendar': return <CalendarView {...p} />; case 'timeline': return <Timeline {...p} />; case 'gantt': return <Gantt {...p} critical={critical} />; case 'workload': return <Workload {...p} />; case 'chart': return <ChartView {...p} />; case 'cards': return <Cards {...p} />; case 'files': return <FilesView {...p} />; case 'list': return <ListView {...p} />; case 'map': return <MapView {...p} />; case 'mindmap': return <MindMap {...p} />; case 'team': return <TeamView {...p} />; case 'form': return <FormView v={v} />; case 'embed': return <EmbedView v={v} />; case 'doc': return <DocView v={v} />; case 'activity': return <div className="h-full overflow-y-auto px-4 pb-10 sm:px-6"><ActivityFeed className="mx-auto max-w-2xl" /></div>; default: return <Table {...p} /> } }
  return <div className="flex h-full min-h-0 flex-col" id="board-view" role="tabpanel" aria-label={view.name}>{alone ? <div className="h-3 shrink-0" /> : <div ref={search}><Toolbar v={v} start={start} onNew={onView}>{tools()}</Toolbar></div>}{q.total > MAX_ITEMS && <p role="status" className="mx-4 mb-2 rounded-md bg-warn-soft px-3 py-1.5 text-sm sm:mx-6">Showing the first {num(MAX_ITEMS)} of {num(q.total)} items. Filter or search to reach the rest.</p>}
    <div className="min-h-0 flex-1">{!alone && q.error && !q.items.length ? <ErrorState error={q.error} retry={() => void q.refetch()} /> : !alone && q.isPending && !b.shared ? load() : body()}</div></div>
}
