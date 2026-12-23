'use client'
/** What an agreement may contain beyond ordinary text: fields, the quote, clauses and page breaks. */
import { Extension, mergeAttributes, Node, NodeViewContent, NodeViewWrapper, ReactNodeViewRenderer, type AnyExtension, type NodeViewProps } from '@tiptap/react'
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { Lock, X } from 'lucide-react'
import { createContext, useContext, type CSSProperties } from 'react'
import { cn } from '@/lib/format'
import { lookup, VAR, type Known } from '@/lib/agreements/content'
import { KIND, personColor } from '@/lib/agreements/fields'
import type { Field, Quote, Recipient } from '@/lib/agreements/types'
import { Icon } from '@/components/icon'
import { QuoteTable } from './quote-table'

type Ctx = { fields: Field[]; people: Pick<Recipient, 'id' | 'name' | 'role'>[]; quote?: Quote | null; selected?: string | null; onSelect?: (nodeId: string) => void; onQuote?: () => void; manages: boolean }
const Context = createContext<Ctx>({ fields: [], people: [], manages: false })
export const NodeContext = Context.Provider

function FieldView({ node, deleteNode, editor, selected }: NodeViewProps) {
  const x = useContext(Context), f = x.fields.find((f) => f.node_id === node.attrs.id), owner = f?.recipient_id ?? f?.role_key, color = personColor(owner, x.people), who = x.people.find((p) => p.id === owner)?.name
  return <NodeViewWrapper as="span" className="inline-block max-w-full align-middle"><span className={cn('mx-0.5 inline-flex h-7 max-w-full items-center gap-1.5 rounded-md border border-dashed px-2 text-sm', (selected || (f && x.selected === f.id)) && 'outline-2 outline-offset-1 outline-accent', !f && 'border-danger! text-danger!')} style={{ borderColor: color, background: `color-mix(in oklab, ${color} 10%, transparent)`, color: `color-mix(in oklab, ${color} 55%, var(--ink))` } as CSSProperties}>
    <button data-action="agreements.nodes.nobody-yet" type="button" contentEditable={false} data-node-field={String(node.attrs.id)} className="flex min-w-0 items-center gap-1.5" onClick={() => x.onSelect?.(String(node.attrs.id))}>{f ? <><Icon name={KIND[f.kind]?.icon} className="size-3.5 shrink-0" /><span className="truncate">{f.label || KIND[f.kind]?.label}</span>{f.required && <span aria-label="required">*</span>}<span className="truncate text-xs">{who ?? 'nobody yet'}</span></> : 'Field without settings'}</button>
    {editor.isEditable && <button data-action="agreements.nodes.remove-field" type="button" contentEditable={false} aria-label={`Remove field ${f?.label ?? ''}`} onClick={deleteNode} className="-me-1 rounded p-0.5 hover:bg-hover"><X className="size-3" /></button>}</span></NodeViewWrapper>
}
export const FieldNode = Node.create({ name: 'field', group: 'inline', inline: true, atom: true, draggable: true, addAttributes: () => ({ id: { default: null } }), parseHTML: () => [{ tag: 'span[data-field]', getAttrs: (e) => ({ id: (e as HTMLElement).getAttribute('data-field') }) }], renderHTML: ({ node, HTMLAttributes }) => ['span', mergeAttributes(HTMLAttributes, { 'data-field': node.attrs.id })], addNodeView: () => ReactNodeViewRenderer(FieldView) })
function QuoteView({ deleteNode, editor, selected }: NodeViewProps) {
  const x = useContext(Context); return <NodeViewWrapper className={cn('my-3 rounded-lg border border-line px-3 pb-1', selected && 'outline-2 outline-accent')} contentEditable={false}><div className="flex items-center gap-2 pt-2 text-xs text-ink-3"><Icon name="receipt-text" className="size-3.5" />{x.quote ? `From ${x.quote.number ?? x.quote.title ?? 'the linked quote'}. Follows the quote until you send.` : 'Quote'}{editor.isEditable && <button data-action="agreements.nodes.remove-quote-table" type="button" aria-label="Remove quote table" onClick={deleteNode} className="ms-auto rounded p-1 hover:bg-hover"><X className="size-3.5" /></button>}</div>
    {x.quote ? <QuoteTable quote={x.quote} /> : <p className="py-3 text-sm text-ink-2">No quote is linked. {x.onQuote && <button data-action="agreements.nodes.link-one" type="button" className="text-accent hover:underline" onClick={x.onQuote}>Link one</button>}</p>}</NodeViewWrapper>
}
export const QuoteNode = Node.create({ name: 'quote_table', group: 'block', atom: true, draggable: true, parseHTML: () => [{ tag: 'div[data-quote]' }], renderHTML: ({ HTMLAttributes }) => ['div', mergeAttributes(HTMLAttributes, { 'data-quote': '' })], addNodeView: () => ReactNodeViewRenderer(QuoteView) })
function ClauseView({ node, deleteNode, editor }: NodeViewProps) {
  const x = useContext(Context), fixed = node.attrs.locked && !x.manages
  return <NodeViewWrapper className="my-3 border-l-2 border-line-strong pl-3"><div contentEditable={false} className="flex items-center gap-1.5 text-xs text-ink-3">{node.attrs.locked && <Lock className="size-3" aria-label="Locked" />}{node.attrs.name || 'Clause'}{fixed && ' · only managers can change it'}{editor.isEditable && <button data-action="agreements.nodes.remove-clause" type="button" aria-label={`Remove clause ${node.attrs.name ?? ''}`} onClick={deleteNode} className="ms-auto rounded p-1 hover:bg-hover"><X className="size-3.5" /></button>}</div><NodeViewContent contentEditable={fixed ? false : undefined} /></NodeViewWrapper>
}
export const ClauseNode = Node.create({ name: 'clause', group: 'block', content: 'block+', defining: true, isolating: true, addAttributes: () => ({ clause_id: { default: null }, name: { default: '' }, locked: { default: false } }), parseHTML: () => [{ tag: 'section[data-clause]' }], renderHTML: ({ HTMLAttributes }) => ['section', mergeAttributes(HTMLAttributes, { 'data-clause': '' }), 0], addNodeView: () => ReactNodeViewRenderer(ClauseView) })
export const PageBreak = Node.create({ name: 'page_break', group: 'block', atom: true, selectable: true, parseHTML: () => [{ tag: 'div[data-page-break]' }], renderHTML: () => ['div', { 'data-page-break': '', class: 'page-break' }] })

/** Shows variables as chips. The text stays plain, so it survives copy, import and the API. */
const variables = (known: () => Known) => Extension.create({ name: 'variables', addProseMirrorPlugins: () => [new Plugin({ key: new PluginKey('variables'), props: { decorations(state) {
  const out: Decoration[] = [], k = known(); state.doc.descendants((n, pos) => { if (n.isText) for (const m of (n.text ?? '').matchAll(VAR)) { const v = lookup(m[1]!.toLowerCase(), k); out.push(Decoration.inline(pos + m.index, pos + m.index + m[0].length, { class: v === null ? 'var var-missing' : 'var', title: v === null ? 'Nothing to fill this in with yet' : v })) } }); return DecorationSet.create(state.doc, out)
} } })] })
export const extensions = (known: () => Known): AnyExtension[] => [FieldNode, QuoteNode, ClauseNode, PageBreak, variables(known)]
