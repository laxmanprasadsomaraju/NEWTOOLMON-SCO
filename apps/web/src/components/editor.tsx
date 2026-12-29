'use client'
/** Rich text, stored as a TipTap document. `RichEditor` writes it; `RichText` renders it without loading an editor. */
import { Extension, type AnyExtension, type Editor, type JSONContent, type Range } from '@tiptap/react'
import Mention from '@tiptap/extension-mention'
import Placeholder from '@tiptap/extension-placeholder'
import { TableKit } from '@tiptap/extension-table'
import TaskItem from '@tiptap/extension-task-item'
import TaskList from '@tiptap/extension-task-list'
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { EditorContent, useEditor, useEditorState } from '@tiptap/react'
import StarterKit from '@tiptap/starter-kit'
import Suggestion, { type SuggestionOptions, type SuggestionProps } from '@tiptap/suggestion'
import { AtSign, Bold, Code, Heading2, Heading3, Italic, Link2, List, ListChecks, ListOrdered, Minus, Paperclip, Quote, Strikethrough, Table, Text, Underline as UnderlineIcon, type LucideIcon } from 'lucide-react'
import { createElement, Fragment, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { Tooltip } from 'radix-ui'
import { createRoot, type Root } from 'react-dom/client'
import { safeUrl } from '@/lib/boards/cells'
import { embedFor, ownFile } from '@/lib/embeds'
import { InlineFile, LinkCard } from '@/components/media'
import { Recorder } from '@/components/recorder'
import { useMembers } from '@/lib/data'
import { cn } from '@/lib/format'
import { Avatar, Button, Input, Popover, Tip } from '@/components/ui'

export type JSONDoc = JSONContent
type Props = { value: JSONDoc | null | undefined; onChange: (json: JSONDoc, text: string) => void; placeholder?: string; editable?: boolean; minimal?: boolean; autoFocus?: boolean; className?: string; label?: string; /** Uploads a file and returns where it can be read; shows the attach button and accepts pasted files. */ onUpload?: (f: File) => Promise<{ name: string; url: string } | null>; /** ⌘Enter. */ onSubmit?: () => void; /** Extra node types, and entries for the / menu that insert them. Read once, when the editor starts. */ extensions?: AnyExtension[]; blocks?: Entry[]; onEditor?: (e: Editor | null) => void; /** Off where the text goes to people outside. */ mentions?: boolean }
const isDoc = (v: unknown): v is JSONDoc => !!v && typeof v === 'object' && (v as JSONDoc).type === 'doc'
/** People named with @ in a document, for the `mentions` field. */
export function mentionsIn(doc: JSONDoc | null | undefined): string[] { const out = new Set<string>(); const walk = (n?: JSONDoc) => { if (n?.type === 'mention' && n.attrs?.id) out.add(String(n.attrs.id)); n?.content?.forEach(walk) }; walk(doc ?? undefined); return [...out] }

export type Entry = { id: string; label: string; hint?: string; icon?: LucideIcon; avatar?: { color?: string; src?: string | null }; run?: (e: Editor, r: Range) => void }
type Menu = { items: Entry[]; at: number; rect: DOMRect | null; pick: (x: Entry) => void }
const BLOCKS: Entry[] = [
  { id: 'text', label: 'Text', icon: Text, run: (e, r) => e.chain().focus().deleteRange(r).setParagraph().run() }, { id: 'h2', label: 'Heading', icon: Heading2, run: (e, r) => e.chain().focus().deleteRange(r).setHeading({ level: 2 }).run() }, { id: 'h3', label: 'Subheading', icon: Heading3, run: (e, r) => e.chain().focus().deleteRange(r).setHeading({ level: 3 }).run() },
  { id: 'todo', label: 'Checklist', icon: ListChecks, run: (e, r) => e.chain().focus().deleteRange(r).toggleTaskList().run() }, { id: 'ul', label: 'Bulleted list', icon: List, run: (e, r) => e.chain().focus().deleteRange(r).toggleBulletList().run() }, { id: 'ol', label: 'Numbered list', icon: ListOrdered, run: (e, r) => e.chain().focus().deleteRange(r).toggleOrderedList().run() },
  { id: 'table', label: 'Table', icon: Table, run: (e, r) => e.chain().focus().deleteRange(r).insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run() }, { id: 'quote', label: 'Quote', icon: Quote, run: (e, r) => e.chain().focus().deleteRange(r).toggleBlockquote().run() }, { id: 'code', label: 'Code block', icon: Code, run: (e, r) => e.chain().focus().deleteRange(r).toggleCodeBlock().run() }, { id: 'hr', label: 'Divider', icon: Minus, run: (e, r) => e.chain().focus().deleteRange(r).setHorizontalRule().run() },
]

export function RichEditor({ value, onChange, placeholder = 'Write something, or press / for blocks', editable = true, minimal, autoFocus, className, label = 'Text editor', onUpload, onSubmit, extensions, blocks, onEditor, mentions = true }: Props) {
  const members = useMembers().data, wrap = useRef<HTMLDivElement>(null), [menu, setMenu] = useState<Menu | null>(null), menuRef = useRef<Menu | null>(null), last = useRef<string>(''), [busy, setBusy] = useState(false)
  // The editor is created once; refs give its callbacks the latest props.
  const live = useRef({ onChange, onSubmit, onUpload, members, editable }); live.current = { onChange, onSubmit, onUpload, members, editable }
  const show = (m: Menu | null) => { menuRef.current = m; setMenu(m) }
  const popup = useMemo((): SuggestionOptions<Entry>['render'] => () => {
    const open = (p: SuggestionProps<Entry>) => show(p.items.length ? { items: p.items, at: 0, rect: p.clientRect?.() ?? null, pick: (x) => p.command(x) } : null)
    return { onStart: open, onUpdate: open, onExit: () => show(null), onKeyDown: ({ event }) => { const m = menuRef.current; if (!m) return false; if (event.key === 'Escape') { event.stopPropagation(); show(null); return true } if (event.key === 'ArrowDown' || event.key === 'ArrowUp') { show({ ...m, at: (m.at + (event.key === 'ArrowDown' ? 1 : -1) + m.items.length) % m.items.length }); return true } if (event.key === 'Enter' || event.key === 'Tab') { m.pick(m.items[m.at]!); return true } return false } }
  }, [])
  const upload = async (e: Editor, files: File[], /** On a line of its own, where it can be played. */ apart?: boolean) => { const up = live.current.onUpload; if (!up || !files.length) return; setBusy(true); try { for (const f of files) { const r = await up(f); if (!r) continue; const link = { type: 'text', text: r.name, marks: [{ type: 'link', attrs: { href: r.url } }] }; e.chain().focus().insertContent(apart ? [{ type: 'paragraph', content: [link] }, { type: 'paragraph' }] : [link, { type: 'text', text: ' ' }]).run() } } finally { setBusy(false) } }
  const editor = useEditor({
    immediatelyRender: false, editable, autofocus: autoFocus ? 'end' : false, content: isDoc(value) ? value : undefined,
    extensions: [
      StarterKit.configure({ heading: { levels: [1, 2, 3] }, link: { openOnClick: false, defaultProtocol: 'https', HTMLAttributes: { rel: 'noopener noreferrer nofollow', target: '_blank' } } }), Placeholder.configure({ placeholder }), TaskList, TaskItem.configure({ nested: true }), TableKit.configure({ table: { resizable: false } }),
      Previews, ...(extensions ?? []), Mention.configure({ HTMLAttributes: { class: 'mention' }, suggestion: { pluginKey: new PluginKey('people'), char: '@', items: ({ query }) => (mentions ? live.current.members ?? [] : []).filter((m) => m.active && m.name.toLowerCase().includes(query.toLowerCase())).slice(0, 8).map((m) => ({ id: m.user_id, label: m.name, avatar: { color: m.color, src: m.avatar_url } })), render: popup } }),
      Extension.create({ name: 'blocks', addProseMirrorPlugins() { return [Suggestion<Entry>({ editor: this.editor, pluginKey: new PluginKey('blocks'), char: '/', startOfLine: false, allow: ({ editor: e }) => !e.isActive('codeBlock'), items: ({ query }) => [...(blocks ?? []), ...BLOCKS].filter((b) => b.label.toLowerCase().includes(query.toLowerCase())), command: ({ editor: e, range, props }) => props.run?.(e, range), render: popup })] }, addKeyboardShortcuts() { return { 'Mod-Enter': () => { if (!live.current.onSubmit) return false; live.current.onSubmit(); return true } } } }),
    ],
    editorProps: {
      attributes: { class: 'prose-ks outline-none', role: 'textbox', 'aria-multiline': 'true', 'aria-label': label },
      handlePaste: (_v, ev) => { const f = [...(ev.clipboardData?.files ?? [])]; if (!f.length || !live.current.onUpload || !ref.current) return false; void upload(ref.current, f); return true },
      handleDrop: (_v, ev) => { const f = [...(ev.dataTransfer?.files ?? [])]; if (!f.length || !live.current.onUpload || !ref.current) return false; ev.preventDefault(); void upload(ref.current, f); return true },
    },
    onUpdate: ({ editor: e }) => { const j = e.getJSON(); last.current = JSON.stringify(j); live.current.onChange(j, e.getText({ blockSeparator: '\n' })) },
  })
  const ref = useRef<Editor | null>(null); ref.current = editor
  useEffect(() => { onEditor?.(editor) }, [editor]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (editor && editor.isEditable !== editable) editor.setEditable(editable, false) }, [editor, editable])
  // Take outside changes (another record, a cleared composer), but never while someone is typing here.
  useEffect(() => { if (!editor) return; const s = isDoc(value) ? JSON.stringify(value) : ''; if (s === last.current || (s && editor.isFocused)) return; last.current = s; if (s !== JSON.stringify(editor.getJSON())) editor.commands.setContent(isDoc(value) ? value : '', { emitUpdate: false }) }, [editor, value])
  const box = wrap.current?.getBoundingClientRect()
  return <div ref={wrap} className={cn('relative', className)} onKeyDown={(e) => { if (e.key === 'Escape' && menu) e.stopPropagation() }}>
    {editable && editor && <Toolbar editor={editor} minimal={minimal} mentions={mentions} busy={busy} onFiles={onUpload && ((f, apart) => void upload(editor, f, apart))} />}
    <EditorContent editor={editor} className={cn('[&_.ProseMirror]:min-h-16', !minimal && '[&_.ProseMirror]:min-h-28')} />
    {menu && box && menu.rect && <div role="listbox" aria-label="Suggestions" className="absolute z-[60] max-h-64 w-60 overflow-y-auto rounded-lg border border-line bg-raised p-1 shadow-2" style={{ left: Math.max(0, Math.min(menu.rect.left - box.left, box.width - 240)), top: menu.rect.bottom - box.top + 4 }}>{menu.items.map((x, i) => <button data-action="editor.open-label" type="button" key={x.id} data-item={x.id} role="option" aria-selected={i === menu.at} ref={i === menu.at ? (n) => n?.scrollIntoView({ block: 'nearest' }) : undefined} onMouseDown={(e) => { e.preventDefault(); menu.pick(x) }} className={cn('flex h-8 w-full items-center gap-2 rounded-md px-2 text-left text-sm hover:bg-hover', i === menu.at && 'bg-hover')}>{x.icon ? <x.icon className="size-4 text-ink-3" /> : <Avatar name={x.label} color={x.avatar?.color} src={x.avatar?.src} size={20} />}<span className="truncate">{x.label}</span></button>)}</div>}
  </div>
}

function Toolbar({ editor, minimal, mentions, busy, onFiles }: { editor: Editor; minimal?: boolean; mentions?: boolean; busy: boolean; onFiles?: (f: File[], apart?: boolean) => void }) {
  const on = useEditorState({ editor, selector: ({ editor: e }) => ({ bold: e.isActive('bold'), italic: e.isActive('italic'), underline: e.isActive('underline'), strike: e.isActive('strike'), h2: e.isActive('heading', { level: 2 }), h3: e.isActive('heading', { level: 3 }), ul: e.isActive('bulletList'), ol: e.isActive('orderedList'), todo: e.isActive('taskList'), quote: e.isActive('blockquote'), code: e.isActive('code'), table: e.isActive('table'), href: e.getAttributes('link').href as string | undefined }) })
  const file = useRef<HTMLInputElement>(null), c = () => editor.chain().focus(), btn = (label: string, I: LucideIcon, active: boolean, run: () => void) => <Tip key={label} label={label}><button data-action="editor.run" type="button" aria-label={label} aria-pressed={active} onMouseDown={(e) => e.preventDefault()} onClick={run} className={cn('grid size-7 place-items-center rounded-md text-ink-2 hover:bg-hover hover:text-ink [&_svg]:size-4', active && 'bg-accent-soft text-accent-ink')}><I /></button></Tip>
  return <div role="toolbar" aria-label="Formatting" className="mb-1 flex flex-wrap items-center gap-0.5">
    {btn('Bold', Bold, on.bold, () => c().toggleBold().run())}{btn('Italic', Italic, on.italic, () => c().toggleItalic().run())}{!minimal && btn('Underline', UnderlineIcon, on.underline, () => c().toggleUnderline().run())}{btn('Strikethrough', Strikethrough, on.strike, () => c().toggleStrike().run())}
    {!minimal && <>{btn('Heading', Heading2, on.h2, () => c().toggleHeading({ level: 2 }).run())}{btn('Subheading', Heading3, on.h3, () => c().toggleHeading({ level: 3 }).run())}</>}
    {btn('Bulleted list', List, on.ul, () => c().toggleBulletList().run())}{!minimal && btn('Numbered list', ListOrdered, on.ol, () => c().toggleOrderedList().run())}{btn('Checklist', ListChecks, on.todo, () => c().toggleTaskList().run())}<LinkButton editor={editor} href={on.href} />
    {mentions && btn('Mention someone', AtSign, false, () => c().insertContent('@').run())}{!minimal && <>{btn('Quote', Quote, on.quote, () => c().toggleBlockquote().run())}{btn('Code', Code, on.code, () => c().toggleCode().run())}{btn('Table', Table, false, () => c().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run())}</>}
    {onFiles && <><Tip label="Attach files"><Button data-action="editor.attach-files" size="icon" variant="ghost" aria-label="Attach files" loading={busy} icon={Paperclip} onClick={() => file.current?.click()} /></Tip><input data-action="editor.file" ref={file} type="file" multiple hidden onChange={(e) => { onFiles([...(e.target.files ?? [])]); e.target.value = '' }} />{mentions && <Recorder onDone={(f) => onFiles([f], true)} />}</>}
    {on.table && <span className="ml-1 flex items-center gap-1 border-l border-line pl-2">{([['Add row', () => c().addRowAfter().run()], ['Add column', () => c().addColumnAfter().run()], ['Remove row', () => c().deleteRow().run()], ['Remove column', () => c().deleteColumn().run()], ['Remove table', () => c().deleteTable().run()]] as const).map(([l, run]) => <Button data-action="editor.toolbar.run" key={l} data-item={l} size="xs" variant="ghost" onMouseDown={(e) => e.preventDefault()} onClick={run}>{l}</Button>)}</span>}
  </div>
}
function LinkButton({ editor, href }: { editor: Editor; href?: string }) {
  const [open, setOpen] = useState(false), [url, setUrl] = useState(''), [bad, setBad] = useState(false)
  const save = () => { const u = safeUrl(url); if (url.trim() && !u) { setBad(true); return } const c = editor.chain().focus().extendMarkRange('link'); if (!u) c.unsetLink().run(); else if (editor.state.selection.empty && !href) c.insertContent([{ type: 'text', text: url.trim(), marks: [{ type: 'link', attrs: { href: u } }] }, { type: 'text', text: ' ' }]).run(); else c.setLink({ href: u }).run(); setOpen(false) }
  return <Popover open={open} onOpenChange={(v) => { setOpen(v); setBad(false); if (v) setUrl(href ?? '') }} trigger={<button data-action="editor.link" type="button" aria-label="Link" aria-pressed={!!href} title="Link" className={cn('grid size-7 place-items-center rounded-md text-ink-2 hover:bg-hover hover:text-ink [&_svg]:size-4', href && 'bg-accent-soft text-accent-ink')}><Link2 /></button>}>
    <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); e.stopPropagation(); save() }}><Input data-action="editor.link-address" autoFocus aria-label="Link address" aria-invalid={bad} placeholder="example.com" value={url} onChange={(e) => { setUrl(e.target.value); setBad(false) }} /><Button data-action="editor.remove" type="submit" variant="primary" className="h-8.5">{href && !url.trim() ? 'Remove' : 'Link'}</Button></form>{bad && <p role="alert" className="mt-1 text-xs text-danger">That isn&apos;t a web address.</p>}
  </Popover>
}

const TAGS: Record<string, string> = { paragraph: 'p', bulletList: 'ul', orderedList: 'ol', listItem: 'li', blockquote: 'blockquote', tableRow: 'tr', hardBreak: 'br', horizontalRule: 'hr' }, MARKS: Record<string, string> = { bold: 'strong', italic: 'em', underline: 'u', strike: 's', code: 'code' }
/** A line holding nothing but links is shown as what they point to, when every one of them can be shown. */
function alone(n: JSONDoc): { key: string; view: ReactNode } | null {
  const parts = (n.content ?? []).filter((x) => x.type !== 'text' || x.text?.trim()), seen: ReactNode[] = [], keys: string[] = []
  for (const t of parts) {
    const href = t.type === 'text' ? safeUrl(String(t.marks?.find((m) => m.type === 'link')?.attrs?.href ?? '')) : '', f = href && ownFile(href, t.text ?? ''); if (!href || !(f || embedFor(href))) return null
    keys.push(href); seen.push(f ? <InlineFile key={href} f={{ ...f, url: `/api/v1/files/${f.id}/content` }} /> : <LinkCard key={href} href={href} label={t.text ?? undefined} />)
  }
  return seen.length ? { key: keys.join(' '), view: seen } : null
}
/** The same previews while writing: drawn under the line, never part of the text. */
const Previews = Extension.create({ name: 'previews', addProseMirrorPlugins() { const roots = new WeakMap<Node, Root>(); return [new Plugin({ key: new PluginKey('previews'), props: { decorations(state) {
  const out: Decoration[] = []
  state.doc.descendants((n, pos) => { if (n.type.name !== 'paragraph') return true; const p = alone(n.toJSON() as JSONDoc); if (p) out.push(Decoration.widget(pos + n.nodeSize, () => { const el = document.createElement('div'); el.contentEditable = 'false'; const r = createRoot(el); r.render(<Tooltip.Provider>{p.view}</Tooltip.Provider>); roots.set(el, r); return el }, { key: p.key, side: -1, ignoreSelection: true, stopEvent: () => true, destroy: (el) => { const r = roots.get(el); setTimeout(() => r?.unmount()) } })); return false })
  return DecorationSet.create(state.doc, out)
} } })] } })
type Render = (n: JSONDoc, kids: ReactNode, key: number | string) => ReactNode | undefined
function node(n: JSONDoc, key: number | string, render?: Render): ReactNode {
  const kids = n.content?.map((c, i) => node(c, i, render)), own = render?.(n, kids, key); if (own !== undefined) return own
  if (n.type === 'text') return (n.marks ?? []).reduce<ReactNode>((c, m) => { if (m.type === 'link') { const h = safeUrl(String(m.attrs?.href ?? '')); return h ? <a data-action="editor.node.link" href={h} target="_blank" rel="noopener noreferrer nofollow">{c}</a> : c } const t = MARKS[m.type]; return t ? createElement(t, null, c) : c }, <Fragment key={key}>{n.text}</Fragment>)
  switch (n.type) {
    case 'doc': return <Fragment key={key}>{kids}</Fragment>
    case 'paragraph': { const only = alone(n); if (only) return <div key={key}>{only.view}</div>; return <p key={key}>{kids ?? <br />}</p> }
    case 'heading': return createElement(`h${Math.min(3, Math.max(1, Number(n.attrs?.level) || 2))}`, { key }, kids)
    case 'codeBlock': return <pre key={key}><code>{kids}</code></pre>
    case 'mention': return <span key={key} className="mention">@{String(n.attrs?.label ?? 'someone')}</span>
    case 'taskList': return <ul key={key} data-type="taskList">{kids}</ul>
    case 'taskItem': return <li key={key}><input data-action="editor.done" type="checkbox" checked={!!n.attrs?.checked} readOnly tabIndex={-1} aria-label={n.attrs?.checked ? 'Done' : 'Not done'} className="pointer-events-none mt-1.5 accent-(--accent)" /><div>{kids}</div></li>
    case 'table': return <table key={key}><tbody>{kids}</tbody></table>
    case 'tableCell': case 'tableHeader': return createElement(n.type === 'tableCell' ? 'td' : 'th', { key, colSpan: Number(n.attrs?.colspan) || undefined, rowSpan: Number(n.attrs?.rowspan) || undefined }, kids)
    case 'hardBreak': case 'horizontalRule': return createElement(TAGS[n.type]!, { key })
    default: { const t = TAGS[n.type ?? '']; return t ? createElement(t, { key }, kids) : <Fragment key={key}>{kids}</Fragment> }
  }
}
export function RichText({ value, className, render }: { value: JSONDoc | string | null | undefined; className?: string; /** Draws node types this file doesn't know, or replaces ones it does. */ render?: Render }) {
  if (!value || (typeof value === 'object' && !isDoc(value))) return null
  return <div className={cn('prose-ks break-words', className)}>{typeof value === 'string' ? value.split(/\n{2,}/).map((p, i) => <p key={i} className="whitespace-pre-wrap">{p}</p>) : node(value, 0, render)}</div>
}
