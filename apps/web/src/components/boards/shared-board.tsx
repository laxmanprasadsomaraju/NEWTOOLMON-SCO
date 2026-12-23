'use client'
/** A board seen through a public link: static data, nothing editable, no private requests. */
import { useMemo, useState } from 'react'
import type { Board, BoardFull, Item, Names, View } from '@/lib/boards/types'
import { NO_NAMES } from '@/lib/boards/types'
import { isDone, isEmpty, valueOf } from '@/lib/boards/cells'
import { Dialog, Empty } from '@/components/ui'
import { CellView } from './cell-view'
import { BoardContext, byPos, SharedItems, sortColumns, type BoardCtx, type PersonInfo } from './context'
import { ViewBodyHost } from './view-body'

type Payload = Partial<BoardFull> & { board: Board; items: Item[]; labels?: Record<string, string>; people?: { id: string; name: string; color?: string }[]; tags?: { id: string; name: string; color: string }[] }
const HIDDEN = new Set(['form', 'files', 'activity'])
const refuse = async () => false as never, noActs = new Proxy({}, { get: () => refuse }) as BoardCtx['act']
export function SharedBoard({ content }: { content: unknown; token?: string }) {
  const raw = content as { object?: Payload; content?: Payload } & Payload, d = raw?.board ? raw : raw?.object?.board ? raw.object : raw?.content?.board ? raw.content : null, [open, setOpen] = useState<string | null>(null), [at, setAt] = useState<string | null>(null)
  const ctx = useMemo((): BoardCtx | null => {
    if (!d) return null; const people = new Map<string, PersonInfo>((d.people ?? []).map((p) => [p.id, { id: p.id, kind: 'user', name: p.name, color: p.color, active: true }])), names: Names = { ...NO_NAMES, users: new Map((d.people ?? []).map((p) => [p.id, p.name])), labels: new Map(Object.entries(d.labels ?? {})), tags: new Map((d.tags ?? []).map((t) => [t.id, { name: t.name, color: t.color }])) }
    return { boardId: d.board.id ?? 'shared', board: { ...d.board, item_name: d.board.item_name ?? 'Item', settings: d.board.settings ?? {} }, groups: byPos(d.groups ?? []), columns: sortColumns(d.columns ?? [], 'item'), subColumns: sortColumns(d.columns ?? [], 'subitem'), views: byPos(d.views ?? []).filter((v) => !HIDDEN.has(v.type)), members: [], access: 'viewer', can: { structure: false, items: false, manage: false }, names, people, weekStart: 1, workdays: [1, 2, 3, 4, 5], hoursPerDay: 8, act: noActs, openItem: setOpen, shared: true }
  }, [d]); if (!ctx || !d) return <Empty title="There's nothing to show" body="Ask whoever sent the link for a new one." />
  const table: View = { id: 'shared', board_id: ctx.boardId, name: ctx.board.name, type: 'table', settings: {}, personal: false, locked: true, is_default: true, position: 0 }, view = ctx.views.find((v) => v.id === at) ?? ctx.views[0] ?? table, item = d.items.find((i) => i.id === open), cols = item?.parent_id ? ctx.subColumns : ctx.columns
  return <BoardContext value={ctx}><SharedItems value={d.items}><div className="flex h-full min-h-0 flex-col"><header className="px-4 pt-4 pb-2 sm:px-6"><h1 className="text-xl">{ctx.board.name}</h1>{ctx.board.description && <p className="text-sm text-ink-2">{ctx.board.description}</p>}{ctx.views.length > 1 && <div role="tablist" aria-label="Views" className="flex gap-3 pt-2">{ctx.views.map((v) => <button data-action="boards.shared-board.open-name" key={v.id} data-item={v.id} role="tab" aria-selected={v.id === view.id} onClick={() => setAt(v.id)} className="border-b-2 border-transparent pb-1 text-sm text-ink-2 aria-selected:border-accent aria-selected:font-medium aria-selected:text-ink">{v.name}</button>)}</div>}</header><div className="min-h-0 flex-1"><ViewBodyHost key={view.id} view={view} /></div></div>
    {item && <Dialog data-action="boards.shared-board.open-name-2" open onOpenChange={() => setOpen(null)} title={item.name} description={item.key}><dl>{cols.filter((c) => c.type !== 'button' && !isEmpty(valueOf(item, c))).map((c) => <div key={c.id} className="flex min-h-9 items-center gap-3 border-b border-line/60"><dt className="w-32 shrink-0 truncate text-sm text-ink-2">{c.name}</dt><dd className="min-w-0 flex-1 text-sm"><CellView col={c} value={valueOf(item, c)} wide names done={isDone(item, cols)} /></dd></div>)}</dl></Dialog>}</SharedItems></BoardContext>
}
