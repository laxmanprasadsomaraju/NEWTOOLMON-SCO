'use client'
import { uuid } from '@/lib/uuid'
import type { Editor, JSONContent } from '@tiptap/react'
import { useQuery } from '@tanstack/react-query'
import { Braces, FileX, Heading2, ImagePlus, List, ListOrdered, Minus, Pilcrow, Quote as QuoteIcon, ReceiptText, SeparatorHorizontal, Table, TextCursorInput, type LucideIcon } from 'lucide-react'
import { toast } from 'sonner'
import { useMemo, useRef, useState } from 'react'
import { api, type Row } from '@/lib/api'
import { useList, useMe } from '@/lib/data'
import { cn, date, human } from '@/lib/format'
import { hasNode, nodeIds, VARIABLES, type Known } from '@/lib/agreements/content'
import { KIND, KINDS } from '@/lib/agreements/fields'
import type { Field, FieldKind, Quote } from '@/lib/agreements/types'
import { RichEditor, type Entry } from '@/components/editor'
import { Button, Dialog, Empty, Menu, SearchInput, Skeleton } from '@/components/ui'
import { Icon } from '@/components/icon'
import { upload, useManages } from '@/components/business'
import { newField, type OwnerKey } from './field-panel'
import { extensions, NodeContext } from './nodes'
import { PdfPlacer, type Person } from './pdf-placer'

type Props = {
  format: 'rich' | 'pdf'; content: JSONContent | null | undefined; onContent: (c: JSONContent) => void; src: string | null; fields: Field[]; onFields: (f: Field[]) => void; people: Person[]; ownerKey?: OwnerKey; active: string | null
  selected: string[]; onSelect: (ids: string[]) => void; known: Known; quote?: Quote | null; onQuote?: () => void; editable: boolean; adding: { kind: FieldKind; n: number } | null; editor: React.RefObject<Editor | null>
}
/** The document itself: text you write, or a PDF you put fields on. */
export function DocArea(p: Props) { return p.format === 'pdf' ? p.src ? <PdfPlacer src={p.src} fields={p.fields} people={p.people} editable={p.editable} selected={p.selected} onSelect={p.onSelect} onChange={p.onFields} placing={p.adding} ownerKey={p.ownerKey} activePerson={p.active} /> : <Empty icon={FileX} title="There is no PDF yet" body="Start again with “A PDF you have”." /> : <Written {...p} /> }
const id = () => `f${uuid().slice(0, 8)}`
const BLOCK = 'text/x-ks-block', FIELDS = ['signature', 'initials', 'date', 'full_name', 'text', 'checkbox'] as FieldKind[]
type Tile = { id: string; label: string; icon: LucideIcon | string; run: (e: Editor) => void }
/** What can go into the text, always in sight. Click puts it at the cursor, dragging puts it anywhere. */
function Palette({ groups, editor }: { groups: [string, Tile[]][]; editor: React.RefObject<Editor | null> }) {
  return <div role="toolbar" aria-label="Blocks" aria-orientation="vertical" className="hidden w-46 shrink-0 content-start gap-4 overflow-y-auto border-r border-line bg-surface p-3 @min-[70rem]/pane:grid">{groups.map(([g, tiles]) => <section key={g} aria-label={g}><h3 className="mb-1.5 text-xs font-medium text-ink-3">{g}</h3><div className="grid grid-cols-2 gap-1.5">{tiles.map((t) => <button key={t.id} data-item={t.id} data-action="agreements.doc-area.block" type="button" draggable onDragStart={(e) => { e.dataTransfer.setData(BLOCK, t.id); e.dataTransfer.effectAllowed = 'copy' }} onMouseDown={(e) => { if (e.detail > 1) e.preventDefault() }} onClick={() => editor.current && t.run(editor.current)} className="grid cursor-grab place-items-center gap-1 rounded-md border border-line px-1 py-2 text-center text-xs leading-tight hover:border-line-strong hover:bg-hover [&_svg]:size-4 [&_svg]:text-ink-3">{typeof t.icon === 'string' ? <Icon name={t.icon} /> : <t.icon />}{t.label}</button>)}</div></section>)}</div>
}
/** Puts a field where the cursor is, and gives it its settings. */
export function insertField(e: Editor, kind: FieldKind, ownerKey: OwnerKey, owner: string | null, fields: Field[]): Field { const f = newField(kind, ownerKey, owner, fields.length, { node_id: id() }); e.chain().focus().insertContent([{ type: 'field', attrs: { id: f.node_id } }, { type: 'text', text: ' ' }]).run(); return f }
function Written({ content, onContent, fields, onFields, people, ownerKey = 'recipient_id', active, selected, onSelect, known, quote, onQuote, editable, editor }: Props) {
  const manages = useManages(), now = useRef({ known, fields, active, people }), gone = useRef(new Map<string, Field>()), [pick, setPick] = useState(false), file = useRef<HTMLInputElement>(null); now.current = { known, fields, active, people }
  const ext = useMemo(() => extensions(() => now.current.known), []), add = (e: Editor, k: FieldKind) => { const f = insertField(e, k, ownerKey, now.current.active ?? now.current.people[0]?.id ?? null, now.current.fields); onFields([...now.current.fields, f]); onSelect([f.id]) }
  // Read once when the editor starts, so these only use refs.
  const blocks = useMemo<Entry[]>(() => [...(['signature', 'date', 'full_name', 'text', 'checkbox'] as FieldKind[]).map((k): Entry => ({ id: `f-${k}`, label: `${KIND[k].label} field`, icon: TextCursorInput, run: (e, r) => { e.chain().focus().deleteRange(r).run(); add(e, k) } })), { id: 'qt', label: 'Quote table', icon: ReceiptText, run: (e, r) => e.chain().focus().deleteRange(r).insertContent({ type: 'quote_table' }).run() }, { id: 'pic', label: 'Picture', icon: ImagePlus, run: (e, r) => { e.chain().focus().deleteRange(r).run(); file.current?.click() } }, { id: 'pb', label: 'Page break', icon: SeparatorHorizontal, run: (e, r) => e.chain().focus().deleteRange(r).insertContent({ type: 'page_break' }).run() }, { id: 'cl', label: 'Clause', icon: Pilcrow, run: (e, r) => { e.chain().focus().deleteRange(r).run(); setPick(true) } }], []) // eslint-disable-line react-hooks/exhaustive-deps
  const change = (c: JSONContent) => {
    onContent(c); const here = new Set(nodeIds(c)), f = now.current.fields, lost = f.filter((x) => x.node_id && !here.has(x.node_id)), back = [...here].filter((n) => !f.some((x) => x.node_id === n)).map((n) => gone.current.get(n)).filter((x): x is Field => !!x)
    // A field cut from the text keeps its settings, so undo and paste bring it back whole.
    lost.forEach((x) => gone.current.set(x.node_id!, x)); if (lost.length || back.length) { onFields([...f.filter((x) => !lost.includes(x)), ...back]); if (lost.some((x) => selected.includes(x.id))) onSelect([]) }
  }
  const put = (x: JSONContent | JSONContent[]) => editor.current?.chain().focus().insertContent(x).run()
  const picture = async (f?: File) => { if (!f) return; if (!/^image\/(png|jpeg)$/.test(f.type)) { toast.error('Use a PNG or JPEG picture'); return } try { const r = await upload(f); put({ type: 'image', attrs: { src: `/api/v1/files/${r.id}/content`, alt: f.name.replace(/\.\w+$/, ''), width: 320 } }) } catch (e) { toast.error((e as Error).message) } }
  const groups: [string, Tile[]][] = [
    ['Text', [{ id: 'h', label: 'Heading', icon: Heading2, run: (e) => e.chain().focus().insertContent({ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Heading' }] }).run() }, { id: 'ul', label: 'List', icon: List, run: (e) => e.chain().focus().toggleBulletList().run() }, { id: 'ol', label: 'Numbered', icon: ListOrdered, run: (e) => e.chain().focus().toggleOrderedList().run() }, { id: 'quote', label: 'Quotation', icon: QuoteIcon, run: (e) => e.chain().focus().toggleBlockquote().run() }, { id: 'table', label: 'Table', icon: Table, run: (e) => e.chain().focus().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run() }, { id: 'hr', label: 'Line', icon: Minus, run: (e) => e.chain().focus().setHorizontalRule().run() }, { id: 'pic', label: 'Picture', icon: ImagePlus, run: () => file.current?.click() }, { id: 'pb', label: 'Page break', icon: SeparatorHorizontal, run: () => put({ type: 'page_break' }) }]],
    ['Ready-made', [{ id: 'clause', label: 'Clause', icon: Pilcrow, run: () => setPick(true) }, ...(hasNode(content, 'quote_table') ? [] : [{ id: 'qt', label: 'Quote table', icon: ReceiptText, run: () => put({ type: 'quote_table' }) }])]],
    ...(people.length ? [['To fill in', FIELDS.map((k) => ({ id: `f-${k}`, label: KIND[k].label, icon: KIND[k].icon, run: (e: Editor) => add(e, k) }))] as [string, Tile[]]] : []),
  ]
  const drop = (ev: React.DragEvent) => { const e = editor.current, t = groups.flatMap((g) => g[1]).find((x) => x.id === ev.dataTransfer.getData(BLOCK)), f = ev.dataTransfer.files[0]; if (!e || !editable || (!t && !f?.type.startsWith('image/'))) return; ev.preventDefault(); ev.stopPropagation(); const pos = e.view.posAtCoords({ left: ev.clientX, top: ev.clientY })?.pos ?? e.state.doc.content.size; e.chain().focus().setTextSelection(pos).run(); if (t) t.run(e); else void picture(f) }
  return <NodeContext value={{ fields, people: people.map((x) => ({ ...x, role: 'signer' as const })), quote, selected: selected[0] ?? null, onSelect: (n) => { const f = fields.find((x) => x.node_id === n); if (f) onSelect([f.id]) }, onQuote, manages }}>
    <div className="flex h-full min-h-0 flex-col">{editable && <input data-action="agreements.doc-area.choose-picture" ref={file} type="file" accept="image/png,image/jpeg" hidden aria-label="Choose a picture" onChange={(e) => { void picture(e.target.files?.[0]); e.target.value = '' }} />}{editable && <div role="toolbar" aria-label="Insert" className="flex flex-wrap items-center gap-1 border-b border-line bg-surface px-3 py-1.5">
      <Menu trigger={<Button data-action="agreements.doc-area.variable" variant="ghost" icon={Braces}>Variable</Button>} items={VARIABLES.flatMap((g) => [{ heading: g.group }, ...g.items.map((v) => ({ act: 'agreements.doc-area.option', label: v.label, onSelect: () => put({ type: 'text', text: `{{${v.key}}}` }) }))]).concat([{ heading: 'Your own' }, { act: 'agreements.doc-area.something-to-fill-in', label: 'Something to fill in', onSelect: () => put({ type: 'text', text: '{{custom.name}}' }) }])} />
      <span className="contents @min-[70rem]/pane:hidden"><Button data-action="agreements.doc-area.picture" variant="ghost" icon={ImagePlus} onClick={() => file.current?.click()}>Picture</Button><Button data-action="agreements.doc-area.clause" variant="ghost" icon={Pilcrow} onClick={() => setPick(true)}>Clause</Button>{!hasNode(content, 'quote_table') && <Button data-action="agreements.doc-area.quote-table" variant="ghost" icon={ReceiptText} onClick={() => put({ type: 'quote_table' })}>Quote table</Button>}<Button data-action="agreements.doc-area.page-break" variant="ghost" icon={SeparatorHorizontal} onClick={() => put({ type: 'page_break' })}>Page break</Button></span>
      <Menu trigger={<Button data-action="agreements.doc-area.field" variant="ghost" icon={TextCursorInput} className="lg:hidden">Field</Button>} items={KINDS.map((k) => ({ act: 'agreements.doc-area.written.option', label: KIND[k].label, onSelect: () => editor.current && add(editor.current, k) }))} /></div>}
      <div className="flex min-h-0 flex-1">{editable && <Palette groups={groups} editor={editor} />}<div onDropCapture={drop} onDragOver={(e) => { if (e.dataTransfer.types.includes(BLOCK)) e.preventDefault() }} className="min-h-0 min-w-0 flex-1 overflow-auto bg-sunken px-3 py-4 sm:px-6 sm:py-6" onPointerDown={(e) => e.target === e.currentTarget && onSelect([])}><div className="mx-auto max-w-[820px] rounded-lg border border-line bg-surface px-5 py-6 shadow-1 sm:px-12 sm:py-10"><RichEditor value={content} onChange={change} editable={editable} extensions={ext} blocks={blocks} onEditor={(e) => { editor.current = e }} mentions={false} label="Agreement text" placeholder="Write the agreement, or press / to insert something" className="[&_.ProseMirror]:min-h-[50vh]" /></div></div></div></div>
    {pick && <PickClause onClose={() => setPick(false)} onPick={(c) => { setPick(false); put({ type: 'clause', attrs: { clause_id: c.id, name: c.name, locked: !!c.locked }, content: c.content?.content ?? [{ type: 'paragraph', content: [{ type: 'text', text: c.content_text ?? c.name }] }] }) }} />}</NodeContext>
}
function PickClause({ onPick, onClose }: { onPick: (c: Row) => void; onClose: () => void }) {
  const [q, setQ] = useState(''), list = useList('clauses', { q, limit: 100, sort: 'category,name' })
  return <Dialog data-action="agreements.doc-area.insert-a-clause" open onOpenChange={(o) => !o && onClose()} title="Insert a clause"><div className="grid gap-3"><SearchInput data-action="agreements.doc-area.search-clauses" value={q} onChange={setQ} placeholder="Search clauses" />{list.isPending ? <Skeleton className="h-40" /> : list.data?.data.length ? <ul className="card divide-y divide-line">{list.data.data.map((c) => <li key={c.id} data-item={c.id}><button data-action="agreements.doc-area.open-name" className="grid w-full gap-0.5 px-3 py-2 text-left hover:bg-hover" onClick={() => onPick(c)}><span className="text-sm font-medium">{c.name}{c.category && <span className="font-normal text-ink-3"> · {c.category}</span>}</span><span className="line-clamp-2 text-xs text-ink-2">{c.content_text}</span></button></li>)}</ul> : <p className="text-sm text-ink-2">{q ? 'No clause matches.' : 'No clauses yet. Add them on the Clauses tab beside Agreements.'}</p>}</div></Dialog>
}
const REF = { company: 'companies', contact: 'contacts', deal: 'deals', project: 'projects', document: 'documents' } as const
/** The records an agreement points at, for the preview of its variables. */
export function useKnown(a: Row, custom: Record<string, unknown>): Known {
  const me = useMe().data, ids = Object.keys(REF).map((k) => a[`${k}_id`] ?? '')
  const q = useQuery({ queryKey: ['agreements', 'known', ...ids], queryFn: async () => Object.fromEntries(await Promise.all(Object.entries(REF).map(async ([k, r]) => [k, a[`${k}_id`] ? await api.get<Row>(`/r/${r}/${a[`${k}_id`]}`).catch(() => null) : null]))) as Partial<Known> })
  return { ...q.data, org: me?.org as unknown as Row, owner: a.owner_id === me?.user.id ? (me?.user as unknown as Row) : a._labels?.owner_id ? { id: a.owner_id, name: a._labels.owner_id } : null, custom, today: date(new Date()), agreement: a } as Known
}
export const labelOf = (key: string) => human(key.replace(/^custom\./, ''))
