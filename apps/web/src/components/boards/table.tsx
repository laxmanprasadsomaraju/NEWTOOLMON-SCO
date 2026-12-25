'use client'
/** The spreadsheet. Only visible rows exist in the DOM; everything else is arithmetic over `flatten()`. */
import { useOpen } from '@/components/shell/panes'
import { Lifted } from '@/components/ui/lifted'
import { closestCenter, DndContext, PointerSensor, pointerWithin, useSensor, useSensors, type CollisionDetection, type DragEndEvent, type DragMoveEvent } from '@dnd-kit/core'
import { useQueries } from '@tanstack/react-query'
import { useVirtualizer } from '@tanstack/react-virtual'
import { Columns2, Archive, Copy, ExternalLink, FolderInput, Link2, ListPlus, PanelRightOpen, Plus, Trash2 } from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { toast } from 'sonner'
import { useStore } from 'zustand'
import { copyText, isDone, isEditable, moveBucket, parseCell, valueOf, type Bucket } from '@/lib/boards/cells'
import { parseTsv, pasteTargets, toTsv } from '@/lib/boards/clipboard'
import { place } from '@/lib/boards/order'
import { overlay, useOverlay, type Patch } from '@/lib/boards/overlay'
import { canDropIn, flatten, heightOf, isCellRow, ROW_H, sectionsOf, type CellRow, type Section } from '@/lib/boards/rows'
import type { Column, Item } from '@/lib/boards/types'
import { HUES } from '@/lib/format'
import { useCan } from '@/lib/data'
import { Button, Checkbox, Confirm, MenuAt } from '@/components/ui'
import type { Edit } from './actions'
import { BatchBar, MoveDialog } from './batch'
import { INLINE, opensEditor } from './cell'
import { makeColorer } from './coloring'
import { AddColumn } from './column-form'
import { ColumnHeader, Resizer } from './column-header'
import { byPos, fetchItems, useBoard, useSharedItems } from './context'
import { createGrid, GridContext, spotKey, togglePick, type GridState, type Spot } from './grid-store'
import { AddRow, FooterRow, GroupHeader } from './group-row'
import { useSchemaActions } from './schema'
import { ItemRow, FOLDED } from './table-row'
import type { ViewState } from './view-state'

const HEAD = 36, colW = (c: Column) => Math.max(64, c.width || 150)
/** Subitems of every open row, loaded on demand and kept live like any other list. */
export function useSubitems(ids: string[]): Map<string, Item[]> {
  const { boardId } = useBoard(), fixed = useSharedItems(), { ops, fresh, added, gone } = useOverlay(), qs = useQueries({ queries: ids.map((id) => ({ enabled: !fixed, queryKey: ['board', boardId, 'items', { parent_id: id }], queryFn: () => fetchItems(boardId, { parent_id: id }) })) }), stamp = qs.map((q) => q.dataUpdatedAt).join()
  return useMemo(() => new Map(ids.map((id, i) => [id, fixed ? byPos(fixed.filter((x) => x.parent_id === id)) : overlay(qs[i]?.data?.items ?? [], { ops, fresh, added, gone }, qs[i]?.dataUpdatedAt, (x) => x.parent_id === id).sort((a, b) => a.position - b.position || a.seq - b.seq)])), [ids.join(), stamp, ops, fresh, added, gone, fixed]) // eslint-disable-line react-hooks/exhaustive-deps
}
const collide: CollisionDetection = (a) => { const kind = a.active.data.current?.kind as string, droppableContainers = a.droppableContainers.filter((d) => (d.data.current?.kind === 'column') === (kind === 'column')), hit = pointerWithin({ ...a, droppableContainers }); return hit.length ? hit : closestCenter({ ...a, droppableContainers }) }
type Drop = { key: string; after: boolean } | null

/** Kept columns let go when they would leave too little room for the rest. */
function usePinned(ref: React.RefObject<HTMLDivElement | null>, upTo: number, nameW: number, widths: number[]) {
  const [room, setRoom] = useState(9999); useEffect(() => { const e = ref.current; if (!e) return; const o = new ResizeObserver(([x]) => setRoom(x!.contentRect.width)); o.observe(e); return () => o.disconnect() }, [ref])
  return upTo && nameW + widths.slice(0, upTo).reduce((a, w) => a + w, 0) < room - 160 ? upTo : 0
}
export function Table({ v, items, by }: { v: ViewState; items: Item[]; by?: Column }) {
  const open2 = useOpen(), b = useBoard(), { act, can, shared, names, columns, subColumns } = b, schema = useSchemaActions(), scroller = useRef<HTMLDivElement>(null), [grid] = useState(createGrid), picked = useStore(grid, (s) => s.picked)
  const [closed, setClosed] = useState<Set<string>>(() => new Set(b.groups.filter((g) => g.collapsed).map((g) => g.id))), [open, setOpen] = useState<Set<string>>(new Set()), [live, setLive] = useState<Record<string, number>>({}), [drag, setDrag] = useState<{ kind: string; label: string } | null>(null), [drop, setDrop] = useState<Drop>(null), [menu, setMenu] = useState<{ x: number; y: number; item: Item } | null>(null), [ask, setAsk] = useState<Item[] | null>(null), [moving, setMoving] = useState<Item | null>(null)
  const h = ROW_H[v.s.row_height ?? 'normal'], cols = v.visible, narrow = typeof window !== 'undefined' && window.innerWidth < 640, nameW = live.name ?? (narrow ? 210 : v.s.name_width ?? 340), folded = v.s.collapsed_columns, widths = useMemo(() => cols.map((c) => folded?.includes(c.key) ? FOLDED : live[c.id] ?? colW(c)), [cols, live, folded]), upTo = narrow ? 0 : cols.findIndex((c) => c.key === v.s.pinned_to) + 1, pinned = usePinned(scroller, upTo, nameW, widths), subWidths = useMemo(() => subColumns.map((c) => live[c.id] ?? colW(c)), [subColumns, live])
  const total = Math.max(nameW + widths.reduce((a, w) => a + w, 0) + 48, open.size ? nameW + subWidths.reduce((a, w) => a + w, 0) + 48 : 0), writable = can.items && !shared, sorted = !!v.s.sort?.length, filtering = !!v.query.filter || !!v.query.q
  const openIds = useMemo(() => [...open], [open]), subs = useSubitems(openIds)
  const sections = useMemo(() => { const all = sectionsOf(items, b.groups, by, names, filtering).filter((s) => !v.s.hide_empty_groups || s.items.length); return by && v.s.groups_reversed ? all.reverse() : all }, [items, b.groups, by, names, filtering, v.s.hide_empty_groups, v.s.groups_reversed]), rows = useMemo(() => flatten(sections, { closed: drag?.kind === 'group' ? new Set(sections.map((s) => s.key)) : closed, open, subs, canAdd: writable, canAddSub: writable }), [sections, closed, open, subs, writable, drag?.kind])
  const cellRows = useMemo(() => rows.filter(isCellRow), [rows]), rowAt = useMemo(() => new Map(cellRows.map((r, i) => [r.key, i])), [cellRows]), flatAt = useMemo(() => new Map(rows.map((r, i) => [r.key, i])), [rows])
  const colorer = useMemo(() => makeColorer(v.s.color_rules, columns, b.me), [v.s.color_rules, columns, b.me])
  const virt = useVirtualizer({ count: rows.length, getScrollElement: () => scroller.current, estimateSize: (i) => heightOf(rows[i]!, h), getItemKey: (i) => rows[i]!.key, overscan: 12, paddingStart: 0, scrollPaddingStart: HEAD, scrollMargin: HEAD })
  useEffect(() => { virt.measure() }, [h, rows, virt])
  // Everything the keyboard and clipboard need, always current without rebuilding their handlers.
  const L = useRef({ cellRows, rowAt, flatAt, cols, subColumns, widths, nameW, writable, names }); L.current = { cellRows, rowAt, flatAt, cols, subColumns, widths, nameW, writable, names }
  const colsOf = (r: CellRow) => (r.t === 'sub' ? L.current.subColumns : L.current.cols), focus = () => scroller.current?.focus({ preventScroll: true })
  /** The rectangle between two spots, over rows of the same kind (items with items, subitems with subitems). */
  const block = useCallback((a: Spot, z: Spot): { rows: CellRow[]; from: number; to: number } => { const { rowAt: ra, cellRows: cr } = L.current, i = ra.get(a.row), j = ra.get(z.row); if (i === undefined || j === undefined) return { rows: [], from: 0, to: 0 }; const kind = cr[i]!.t; return { rows: cr.slice(Math.min(i, j), Math.max(i, j) + 1).filter((r) => r.t === kind), from: Math.min(a.col, z.col), to: Math.max(a.col, z.col) } }, [])
  const go = useCallback((at: Spot, extend = false) => { grid.setState((s) => { const anchor = extend ? s.anchor ?? s.at ?? at : at; let range: GridState['range'] = null; if (extend && (anchor.row !== at.row || anchor.col !== at.col)) { const r = block(anchor, at); range = new Set(r.rows.flatMap((x) => Array.from({ length: r.to - r.from + 1 }, (_, k) => spotKey(x.key, r.from + k)))) } return { at, anchor, range, edit: null } }) }, [grid, block])
  const reveal = useCallback((s: Spot) => { const i = L.current.flatAt.get(s.row); if (i !== undefined) virt.scrollToIndex(i); const el = scroller.current; if (el && s.col > 0) { const x = L.current.nameW + L.current.widths.slice(0, s.col - 1).reduce((a, w) => a + w, 0), w = L.current.widths[s.col - 1] ?? 0; if (x + w > el.scrollLeft + el.clientWidth) el.scrollLeft = x + w - el.clientWidth + 8; else if (x < el.scrollLeft + L.current.nameW) el.scrollLeft = x - L.current.nameW } }, [virt])
  const step = useCallback((dy: number, dx: number, extend = false) => { const { at } = grid.getState(), { cellRows: cr, rowAt: ra } = L.current; if (!cr.length) return; if (!at || !ra.has(at.row)) { go({ row: cr[0]!.key, col: 0 }); return } const r = cr[Math.max(0, Math.min(cr.length - 1, ra.get(at.row)! + dy))]!, next = { row: r.key, col: Math.max(0, Math.min(colsOf(r).length, at.col + dx)) }; go(next, extend); reveal(next) }, [grid, go, reveal]) // eslint-disable-line react-hooks/exhaustive-deps
  const endEdit = useCallback((move?: 'down' | 'right' | 'left') => { grid.setState({ edit: null }); focus(); if (move === 'down') step(1, 0); else if (move) step(0, move === 'right' ? 1 : -1) }, [grid, step])
  const target = (): { r: CellRow; c?: Column } | null => { const { at } = grid.getState(), i = at && L.current.rowAt.get(at.row), r = i === null || i === undefined ? undefined : L.current.cellRows[i]; return r ? { r, c: at!.col ? colsOf(r)[at!.col - 1] : undefined } : null }
  const selection = () => { const { at, anchor } = grid.getState(); return at ? block(anchor ?? at, at) : { rows: [], from: 0, to: 0 } }
  const beginEdit = (initial?: string) => { const t = target(); if (!t || !writable) return; if (!t.c) { grid.setState({ edit: { initial }, range: null }); return } if (t.c.locked && !can.manage) { toast(`${t.c.name} can only be changed by board owners`); return } if (opensEditor(t.c) && !['checkbox', 'rating', 'vote', 'button'].includes(t.c.type)) grid.setState({ edit: { initial }, range: null }); else if (t.c.type === 'checkbox') void act.set(t.r.item, t.c.key, valueOf(t.r.item, t.c) ? null : true); else if (t.c.type === 'button') void act.press(t.r.item, t.c.key) }
  const nudge = (d: number) => { const t = target(); if (!t || sorted || t.r.t !== 'item') return; const i = t.r.index + d; if (i >= 0 && i < t.r.s.items.length) void dropRows([t.r.item], t.r.s, i, t.r.s) }

  const onKey = (e: React.KeyboardEvent) => {
    // Popovers and dialogs are portalled, but React still bubbles their keys here.
    if (e.target !== scroller.current) return
    const mod = e.metaKey || e.ctrlKey, jump = mod ? 1e6 : 1, move = { ArrowUp: [-jump, 0], ArrowDown: [jump, 0], ArrowLeft: [0, -jump], ArrowRight: [0, jump], PageUp: [-15, 0], PageDown: [15, 0], Home: [0, -1e6], End: [0, 1e6] }[e.key]
    if (move) { e.preventDefault(); if (e.altKey && move[0]) nudge(Math.sign(move[0]!)); else step(move[0]!, move[1]!, e.shiftKey); return }
    const t = target()
    if (e.key === 'Tab') { if (t && !(e.shiftKey ? grid.getState().at!.col === 0 : grid.getState().at!.col >= colsOf(t.r).length)) { e.preventDefault(); step(0, e.shiftKey ? -1 : 1) } return }
    if (!t) return
    if (e.key === 'Enter') { e.preventDefault(); if (e.shiftKey || shared) b.openItem(t.r.item.id); else beginEdit() }
    else if (e.key === 'Escape') { e.preventDefault(); const s = grid.getState(); if (s.range) grid.setState({ range: null, anchor: s.at }); else if (s.picked.size) grid.setState({ picked: new Set() }); else grid.setState({ at: null, anchor: null }) }
    else if (e.key === ' ') { e.preventDefault(); if (e.shiftKey) togglePick(grid, [t.r.item.id], !grid.getState().picked.has(t.r.item.id)); else if (t.c?.type === 'checkbox') beginEdit(); else b.openItem(t.r.item.id) }
    else if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); clear() }
    else if (mod && e.key.toLowerCase() === 'a') { e.preventDefault(); grid.setState({ picked: new Set(items.map((i) => i.id)) }) }
    else if (writable && e.key.length === 1 && !mod && !e.altKey && (!t.c || INLINE.has(t.c.type) || t.c.type === 'long_text')) { e.preventDefault(); beginEdit(e.key) }
  }
  function clear() { if (!writable) return; const s = selection(), edits: Edit[] = s.rows.flatMap((r) => { const cells = Object.fromEntries(colsOf(r).slice(Math.max(0, s.from - 1), s.to).filter((c) => isEditable(c) && r.item.cells[c.key] !== undefined && r.item.cells[c.key] !== null).map((c) => [c.key, null])); return Object.keys(cells).length ? [{ item: r.item, patch: { cells } }] : [] }); if (edits.length) void act.edit(edits, 'Clear cells') }
  const onCopy = (e: React.ClipboardEvent) => { if (e.target !== scroller.current) return; const s = selection(); if (!s.rows.length) return; e.preventDefault(); e.clipboardData.setData('text/plain', toTsv(s.rows.map((r) => { const l = colsOf(r); return Array.from({ length: s.to - s.from + 1 }, (_, k) => { const c = s.from + k; return c === 0 ? r.item.name : l[c - 1] ? copyText(l[c - 1]!, valueOf(r.item, l[c - 1]), names) : '' }) }))); if (e.type === 'cut') clear() }
  const onPaste = (e: React.ClipboardEvent) => {
    if (e.target !== scroller.current || !writable) return
    const text = e.clipboardData.getData('text/plain'), s = selection(); if (!text || !s.rows.length) return; e.preventDefault()
    const all = L.current.cellRows.filter((r) => r.t === s.rows[0]!.t), at = all.findIndex((r) => r.key === s.rows[0]!.key), data = parseTsv(text), patches = new Map<string, { item: Item; patch: Patch }>(); let skipped = 0
    for (const c of pasteTargets(data, { row: at, col: s.from, rows: s.rows.length, cols: s.to - s.from + 1 }, { rows: all.length, cols: colsOf(all[0]!).length + 1 })) {
      const r = all[c.row]!, p = patches.get(r.item.id) ?? { item: r.item, patch: {} as Patch }; if (c.col === 0) { if (c.text.trim()) { p.patch.name = c.text.trim(); patches.set(r.item.id, p) } continue }
      const col = colsOf(r)[c.col - 1]!, v2 = parseCell(col, c.text, names); if (!v2.ok) { skipped++; continue } p.patch.cells = { ...p.patch.cells, [col.key]: v2.value }; patches.set(r.item.id, p)
    }
    if (patches.size) void act.edit([...patches.values()], 'Paste')
    // Rows past the end of the table become new items when a whole list is pasted at the name column.
    const extra = s.from === 0 && !sorted ? data.slice(all.length - at) : []; if (extra.length) { const sec = s.rows.at(-1)!.s; void (async () => { for (const row of extra.slice(0, 200)) if (row[0]?.trim()) await act.create({ name: row[0].trim(), group_id: sec.group?.id ?? null, cells: Object.fromEntries(row.slice(1).flatMap((t, i) => { const c = cols[i], p = c && parseCell(c, t, names); return c && p?.ok && p.value !== null ? [[c.key, p.value]] : [] })) }) })() }
    if (skipped) toast(`${skipped} ${skipped === 1 ? 'cell was' : 'cells were'} left as is`, { description: "The pasted text doesn't fit those columns." })
  }

  const hit = (e: React.PointerEvent | React.MouseEvent): Spot | null => { const c = (e.target as HTMLElement).closest?.<HTMLElement>('[data-row]'); return c && scroller.current?.contains(c) ? { row: c.dataset.row!, col: Number(c.dataset.col) } : null }, brush = useRef<Spot | null>(null), swept = useRef(false), was = useRef<string>('')
  const onDown = (e: React.PointerEvent) => { if (e.button !== 0 || (e.target as HTMLElement).closest('button,input,a,[role=checkbox]')) return; const s = hit(e); if (!s) return; const cur = grid.getState().at; was.current = cur ? spotKey(cur.row, cur.col) : ''; swept.current = false; focus(); go(s, e.shiftKey); if (e.pointerType === 'mouse') { brush.current = s; e.preventDefault() } }
  const onOver = (e: React.PointerEvent) => { if (!brush.current || !(e.buttons & 1)) { brush.current = null; return } const s = hit(e); if (s && (s.row !== brush.current.row || s.col !== brush.current.col || swept.current)) { swept.current = true; go(s, true) } }
  const onClick = (e: React.MouseEvent) => { if (swept.current || e.shiftKey || (e.target as HTMLElement).closest('button,input,a,[role=checkbox]')) return; const s = hit(e), t = s && target(); if (!s || !t) return; const again = was.current === spotKey(s.row, s.col); if (!t.c ? again : INLINE.has(t.c.type) ? again : !['checkbox', 'button', 'rating', 'vote', 'time_tracking'].includes(t.c.type)) beginEdit() }

  /** Puts rows into a section at an index, changing group or grouped value as needed. */
  async function dropRows(moved: Item[], to: Section, index: number, from: Section) {
    const ids = moved.map((i) => i.id), rest = to.items.filter((i) => !ids.includes(i.id)), at = Math.max(0, Math.min(rest.length, index)), bucket: Bucket = { key: to.key, label: to.label, color: to.color, value: to.value }
    if (by && to.key !== from.key) { if (!canDropIn(by)) { toast(`Items can't be moved between ${by.name.toLowerCase()} groups by dragging`); return } if (!(await act.edit(moved.map((item) => ({ item, patch: { cells: { [by.key]: moveBucket(by, item, from.key, bucket) } } })), 'Move'))) return }
    if (sorted) { if (!by && to.key !== from.key) await act.edit(moved.map((item) => ({ item, patch: { group_id: to.group?.id ?? null } })), 'Move'); return }
    const byId = new Map([...rest, ...moved].map((i) => [i.id, i])); await act.reorder(place(rest, ids, at).map((p) => ({ ...p, group_id: by ? byId.get(p.id)!.group_id : ids.includes(p.id) ? to.group?.id ?? null : byId.get(p.id)!.group_id })), [...rest, ...moved])
  }
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 5 } })), below = (e: DragMoveEvent | DragEndEvent) => { const a = e.active.rect.current.translated, o = e.over?.rect; return !!a && !!o && a.top + a.height / 2 > o.top + o.height / 2 }
  const onMove = (e: DragMoveEvent) => { const d = e.over?.data.current; setDrop(d?.kind === 'row' && e.active.data.current?.kind === 'row' ? { key: (d.row as CellRow).key, after: below(e) } : null) }
  const onDrop = (e: DragEndEvent) => {
    setDrag(null); setDrop(null); const a = e.active.data.current, o = e.over?.data.current; if (!a || !o) return
    if (a.kind === 'column') { const c = a.col as Column, t = o.col as Column; if (!t || c.id === t.id) return; const keys = v.columns.map((x) => x.key).filter((k) => k !== c.key), i = keys.indexOf(t.key), fwd = v.columns.indexOf(c) < v.columns.indexOf(t); keys.splice(i + (fwd ? 1 : 0), 0, c.key); v.keep({ column_order: keys }); return }
    if (a.kind === 'group') { const g = (a.s as Section).group!, t = ((o.s ?? (o.row as CellRow)?.s) as Section | undefined)?.group; if (!t || t.id === g.id) return; const rest = b.groups.filter((x) => x.id !== g.id), i = rest.findIndex((x) => x.id === t.id), fwd = b.groups.findIndex((x) => x.id === g.id) < b.groups.findIndex((x) => x.id === t.id); for (const p of place(rest, [g.id], i + (fwd ? 1 : 0))) void schema.updateGroup(p.id, { position: p.position }); return }
    const row = a.row as CellRow
    if (row.t === 'sub') { const t = o.row as CellRow | undefined; if (t?.t !== 'sub' || t.parent.id !== row.parent.id || t.item.id === row.item.id) return; const list = (subs.get(row.parent.id) ?? []).filter((i) => i.id !== row.item.id), i = list.findIndex((x) => x.id === t.item.id) + (below(e) ? 1 : 0); void act.reorder(place(list, [row.item.id], i).map((p) => ({ ...p, group_id: row.item.group_id })), [...list, row.item]); return }
    const sel = grid.getState().picked, moved = sel.has(row.item.id) ? items.filter((i) => sel.has(i.id)) : [row.item]
    if (o.kind === 'row') { const t = o.row as CellRow; if (moved.some((m) => m.id === t.item.id)) return; const anchor = t.t === 'sub' ? t.parent.id : t.item.id, rest = t.s.items.filter((i) => !moved.includes(i)); void dropRows(moved, t.s, rest.findIndex((i) => i.id === anchor) + (t.t === 'sub' || below(e) ? 1 : 0), row.s) } else { const s = o.s as Section; void dropRows(moved, s, o.kind === 'group' ? 0 : s.items.length, row.s) }
  }

  const may = useCan(), known = useMemo(() => { const m = new Map(items.map((i) => [i.id, i])); subs.forEach((l) => l.forEach((i) => m.set(i.id, i))); return m }, [items, subs]), chosen = useMemo(() => [...picked].flatMap((id) => known.get(id) ?? []), [picked, known]), clearPicked = () => grid.setState({ picked: new Set() })
  const toggle = useCallback((id: string) => setOpen((s) => { const n = new Set(s); if (!n.delete(id)) n.add(id); return n }), []), toggleGroup = (k: string) => setClosed((s) => { const n = new Set(s); if (!n.delete(k)) n.add(k); return n })
  const onMenu = useCallback((e: React.MouseEvent, item: Item) => { if (shared || item.id.startsWith('tmp-') || (e.target as HTMLElement).closest('input,a')) return; e.stopPropagation(); e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY, item }) }, [shared]), active = useStore(grid, (s) => (s.at ? spotKey(s.at.row, s.at.col) : undefined))
  const live1 = useCallback((id: string) => (w: number | null) => setLive((l) => { const n = { ...l }; if (w === null) delete n[id]; else n[id] = w; return n }), []), dropLine = drop && flatAt.has(drop.key) ? virt.getVirtualItems().find((x) => x.key === drop.key) : null
  return <GridContext.Provider value={grid}><DndContext sensors={sensors} collisionDetection={collide} onDragStart={(e) => { const d = e.active.data.current!; setDrag({ kind: d.kind, label: d.kind === 'row' ? (picked.has((d.row as CellRow).item.id) && picked.size > 1 ? `${picked.size} items` : (d.row as CellRow).item.name) : d.kind === 'group' ? (d.s as Section).label : (d.col as Column).name }) }} onDragMove={onMove} onDragCancel={() => { setDrag(null); setDrop(null) }} onDragEnd={onDrop}>
    <div data-action="boards.table.add-group" ref={scroller} role="treegrid" aria-label={b.board.name} aria-rowcount={rows.length} aria-colcount={cols.length + 1} aria-multiselectable aria-activedescendant={active} tabIndex={0} onKeyDown={onKey} onCopy={onCopy} onCut={onCopy} onPaste={onPaste} onPointerDown={onDown} onPointerOver={onOver} onPointerUp={() => { brush.current = null }} onClick={onClick} className="relative h-full overflow-auto overscroll-contain outline-none">
      <div style={{ width: total }} className="relative min-w-full">
        <div role="row" style={{ height: HEAD, width: total }} className="sticky top-0 z-20 flex border-y border-line bg-bg"><div role="columnheader" style={{ width: nameW }} className="sticky left-0 z-20 flex shrink-0 items-center border-r border-line bg-bg text-xs font-medium text-ink-2">{writable && <span className="flex w-11 justify-end pr-1.5"><Checkbox data-action="boards.table.select-all" label="Select all" checked={picked.size ? (picked.size >= items.length ? true : 'indeterminate') : false} onChange={(on) => grid.setState({ picked: new Set(on ? items.map((i) => i.id) : []) })} /></span>}<span className="flex-1 truncate pl-6">{b.board.item_name}</span>{!shared && <Resizer min={160} width={nameW} label="Name width" onLive={(w) => live1('name')(w)} onEnd={(w) => { live1('name')(null); v.keep({ name_width: w }) }} />}</div>
          {cols.map((c, i) => <ColumnHeader key={c.id} left={i < pinned ? nameW + widths.slice(0, i).reduce((a, w) => a + w, 0) : undefined} col={c} width={widths[i]!} onLive={live1(c.id)} v={v} />)}{can.structure && !shared && <div className="grid w-12 place-items-center"><AddColumn /></div>}</div>
        <div role="rowgroup" style={{ height: virt.getTotalSize() }} className="relative">{virt.getVirtualItems().map((x) => { const r = rows[x.index]!, top = x.start - HEAD, common = { s: r.s, top, total, nameW }
          switch (r.t) {
            case 'group': return <GroupHeader key={r.key} {...common} open={r.open} onToggle={() => toggleGroup(r.s.key)} onAll={(o) => setClosed(new Set(o ? [] : sections.map((s) => s.key)))} onSelect={(l) => togglePick(grid, l.map((i) => i.id), true)} onScroll={(k) => setTimeout(() => { const i = L.current.flatAt.get(`g|${k}`); if (i !== undefined) virt.scrollToIndex(i, { align: 'center' }) }, 300)} />
            case 'item': case 'sub': { const col = r.t === 'item' ? colorer?.(r.item) : undefined; return <ItemRow key={r.key} row={r} top={top} h={x.size} cols={r.t === 'sub' ? subColumns : cols} widths={r.t === 'sub' ? subWidths : widths} nameW={nameW} total={total} index={x.index} done={isDone(r.item, r.t === 'sub' ? subColumns : columns)} canDrag={writable && (r.t === 'item' || !sorted)} color={col?.row} cells={col?.cells} endEdit={endEdit} onToggle={toggle} onMenu={onMenu} tall={h > 40} pinned={r.t === 'sub' ? 0 : pinned} /> }
            case 'subhead': return <div key={r.key} role="row" style={{ top, height: x.size, width: total }} className="absolute left-0 flex bg-sunken/60"><div role="columnheader" style={{ width: nameW }} className="sticky left-0 z-10 flex shrink-0 items-center border-r border-line bg-sunken pl-12 text-xs text-ink-3">Subitems</div>{subColumns.map((c, i) => <ColumnHeader key={c.id} sub col={c} width={subWidths[i]!} onLive={live1(c.id)} v={v} />)}{can.structure && !shared && <div className="grid w-12 place-items-center"><AddColumn scope="subitem" align="start" /></div>}</div>
            case 'add': case 'addsub': return <AddRow key={r.key} {...common} h={x.size} by={by} parent={r.t === 'addsub' ? r.parent : undefined} onLeave={focus} />
            case 'foot': return <FooterRow key={r.key} {...common} pinned={pinned} cols={cols} widths={widths} />
            default: return null
          } })}{dropLine && <div aria-hidden className="pointer-events-none absolute left-0 z-20 h-0.5 bg-accent" style={{ top: dropLine.start - HEAD + (drop!.after ? dropLine.size : 0) - 1, width: total }} />}</div>
        {can.structure && !shared && !by && !filtering && <div className="sticky left-0 w-fit p-3 pb-24"><Button data-action="boards.table.add-group-2" icon={Plus} onClick={() => void schema.addGroup({ name: 'New group', color: HUES[b.groups.length % HUES.length], position: (b.groups.at(-1)?.position ?? 0) + 1024 })}>Add group</Button></div>}
      </div>
    </div><Lifted dropAnimation={null}>{drag && <div className="w-fit max-w-72 truncate rounded-md border border-line bg-raised px-3 py-1.5 text-sm font-medium shadow-2">{drag.label}</div>}</Lifted></DndContext>
    {writable && <BatchBar items={chosen} onClear={clearPicked} />}
    <MenuAt at={menu} onClose={() => setMenu(null)} items={menu ? [{ act: 'boards.table.open', label: 'Open', icon: PanelRightOpen, shortcut: '⇧↵', onSelect: () => b.openItem(menu.item.id) }, { act: 'boards.table.open-beside', label: 'Open beside', icon: Columns2, onSelect: () => open2.beside(`/items/${menu.item.id}`, menu.item.name) }, { act: 'boards.table.open-tab', label: 'Open in a new tab', icon: ExternalLink, onSelect: () => open2.tab(`/items/${menu.item.id}`) }, { act: 'boards.table.copy-link', label: 'Copy link', icon: Link2, onSelect: () => { void navigator.clipboard.writeText(`${location.origin}/items/${menu.item.id}`); toast('Link copied') } }, ...(writable ? ['separator' as const, !menu.item.parent_id && { act: 'boards.table.add-subitem', label: 'Add subitem', icon: ListPlus, onSelect: () => { setOpen((s) => new Set([...s, menu.item.id])); void act.create({ name: 'New subitem', parent_id: menu.item.id }) } }, { act: 'boards.table.duplicate', label: 'Duplicate', icon: Copy, onSelect: () => void act.duplicate([menu.item.id]) }, !menu.item.parent_id && { act: 'boards.table.move-to-group', label: 'Move to group', icon: FolderInput, items: b.groups.map((g) => ({ act: 'boards.table.option', label: g.name, checked: g.id === menu.item.group_id, onSelect: () => void act.edit([{ item: menu.item, patch: { group_id: g.id } }], 'Move') })) }, !menu.item.parent_id && { act: 'boards.table.move-to-another-board', label: 'Move to another board', icon: FolderInput, onSelect: () => setMoving(menu.item) }, { act: 'boards.table.archive', label: 'Archive', icon: Archive, onSelect: () => void act.archive([menu.item.id]) }, 'separator' as const, may('work', 'delete') && { act: 'boards.table.delete', label: 'Delete', icon: Trash2, danger: true, onSelect: () => (menu.item.subitem_count ? setAsk([menu.item]) : void act.remove([menu.item.id])) }] : [])] : []} />
    {moving && <MoveDialog items={[moving]} onClose={() => setMoving(null)} />}
    <Confirm data-action="boards.table.delete-2" open={!!ask} onOpenChange={() => setAsk(null)} title={`Delete ${ask?.[0]?.name ?? 'item'}?`} body={`Its ${ask?.[0]?.subitem_count ?? 0} subitems go to the trash with it.`} action="Delete" onConfirm={() => { void act.remove(ask!.map((i) => i.id)); setAsk(null) }} />
  </GridContext.Provider>
}
