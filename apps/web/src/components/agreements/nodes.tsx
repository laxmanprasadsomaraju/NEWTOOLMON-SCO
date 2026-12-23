'use client'
/** What an agreement may contain beyond ordinary text: fields, the quote, clauses and page breaks. */
import { Extension, mergeAttributes, Node, NodeViewContent, NodeViewWrapper, ReactNodeViewRenderer, type AnyExtension, type NodeViewProps } from '@tiptap/react'
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { Lock, X } from 'lucide-react'
import { createContext, Fragment, useContext, type CSSProperties } from 'react'
import type { Row } from '@/lib/api'
import { cn, money, num } from '@/lib/format'
import { lookup, VAR, type Known } from '@/lib/agreements/content'
import { KIND, personColor } from '@/lib/agreements/fields'
import type { Field, Recipient } from '@/lib/agreements/types'
import { Icon } from '@/components/icon'

type Ctx = { fields: Field[]; people: Pick<Recipient, 'id' | 'name' | 'role'>[]; quote?: { document: Row; lines: Row[] } | null; selected?: string | null; onSelect?: (nodeId: string) => void; onQuote?: () => void; manages: boolean }
const Context = createContext<Ctx>({ fields: [], people: [], manages: false })
export const NodeContext = Context.Provider

export type QuoteWords = { item: string; qty: string; price: string; amount: string; total: string; subtotal: string; tax: string; optional: string }
/** The quote as it stands. Prices are never typed here: the quote is their only home. */
export function QuoteTable({ quote, words: l = { item: 'Item', qty: 'Qty', price: 'Price', amount: 'Amount', total: 'Total', subtotal: 'Subtotal', tax: 'Tax', optional: 'optional' } }: { quote: { document: Row; lines: Row[] }; words?: QuoteWords }) {
  const d = quote.document, c = d.currency, lines = quote.lines.filter((x) => !x.optional || x.selected), tax = Number(d.tax_total ?? Number(d.total ?? 0) - Number(d.subtotal ?? 0))
  const sum = (label: string, v: unknown, strong?: boolean) => <tr key={label}><td colSpan={4} className={cn('border-0! text-end!', strong && 'font-semibold')}><span className={strong ? '' : 'text-ink-2'}>{label}</span> <span className="ms-3">{money(v, c)}</span></td></tr>
  return <div className="my-3 overflow-x-auto"><table className="w-full text-sm"><thead><tr><th>{l.item}</th><th className="text-end!">{l.qty}</th><th className="text-end! max-sm:hidden">{l.price}</th><th className="text-end!">{l.amount}</th></tr></thead>
    <tbody>{lines.map((x, i) => <Fragment key={x.id ?? i}>{x.section && x.section !== lines[i - 1]?.section && <tr><td colSpan={4} className="font-semibold">{x.section}</td></tr>}<tr><td><span className="font-medium">{x.name}</span>{x.optional && <span className="text-ink-3"> · {l.optional}</span>}{x.description && <span className="block text-xs whitespace-pre-line text-ink-2">{x.description}</span>}</td><td className="text-end! whitespace-nowrap">{x.quantity != null ? num(x.quantity) : ''}{x.unit ? ` ${x.unit}` : ''}</td><td className="text-end! max-sm:hidden">{x.unit_price != null ? money(x.unit_price, c) : ''}</td><td className="text-end!">{x.amount != null ? money(x.amount, c) : ''}</td></tr></Fragment>)}</tbody>
    <tfoot>{tax !== 0 && [sum(l.subtotal, d.subtotal), sum(l.tax, tax)]}{sum(l.total, d.total, true)}</tfoot></table></div>
}
function FieldView({ node, deleteNode, editor, selected }: NodeViewProps) {
  const x = useContext(Context), f = x.fields.find((f) => f.node_id === node.attrs.id), owner = f?.recipient_id ?? f?.role_key, color = personColor(owner, x.people), who = x.people.find((p) => p.id === owner)?.name
  return <NodeViewWrapper as="span" className="inline-block max-w-full align-middle"><span className={cn('mx-0.5 inline-flex h-7 max-w-full items-center gap-1.5 rounded-md border border-dashed px-2 text-sm', (selected || (f && x.selected === f.id)) && 'outline-2 outline-offset-1 outline-accent', !f && 'border-danger! text-danger!')} style={{ borderColor: color, background: `color-mix(in oklab, ${color} 10%, transparent)`, color: `color-mix(in oklab, ${color} 55%, var(--ink))` } as CSSProperties}>
    <button type="button" contentEditable={false} data-node-field={String(node.attrs.id)} className="flex min-w-0 items-center gap-1.5" onClick={() => x.onSelect?.(String(node.attrs.id))}>{f ? <><Icon name={KIND[f.kind]?.icon} className="size-3.5 shrink-0" /><span className="truncate">{f.label || KIND[f.kind]?.label}</span>{f.required && <span aria-label="required">*</span>}<span className="truncate text-xs">{who ?? 'nobody yet'}</span></> : 'Field without settings'}</button>
    {editor.isEditable && <button type="button" contentEditable={false} aria-label={`Remove field ${f?.label ?? ''}`} onClick={deleteNode} className="-me-1 rounded p-0.5 hover:bg-hover"><X className="size-3" /></button>}</span></NodeViewWrapper>
}
export const FieldNode = Node.create({ name: 'field', group: 'inline', inline: true, atom: true, draggable: true, addAttributes: () => ({ id: { default: null } }), parseHTML: () => [{ tag: 'span[data-field]', getAttrs: (e) => ({ id: (e as HTMLElement).getAttribute('data-field') }) }], renderHTML: ({ node, HTMLAttributes }) => ['span', mergeAttributes(HTMLAttributes, { 'data-field': node.attrs.id })], addNodeView: () => ReactNodeViewRenderer(FieldView) })
function QuoteView({ deleteNode, editor, selected }: NodeViewProps) {
  const x = useContext(Context); return <NodeViewWrapper className={cn('my-3 rounded-lg border border-line px-3 pb-1', selected && 'outline-2 outline-accent')} contentEditable={false}><div className="flex items-center gap-2 pt-2 text-xs text-ink-3"><Icon name="receipt-text" className="size-3.5" />{x.quote ? `From ${x.quote.document.number ?? x.quote.document.title ?? 'the linked quote'}. Follows the quote until you send.` : 'Quote'}{editor.isEditable && <button type="button" aria-label="Remove quote table" onClick={deleteNode} className="ms-auto rounded p-1 hover:bg-hover"><X className="size-3.5" /></button>}</div>
    {x.quote ? <QuoteTable quote={x.quote} /> : <p className="py-3 text-sm text-ink-2">No quote is linked. {x.onQuote && <button type="button" className="text-accent hover:underline" onClick={x.onQuote}>Link one</button>}</p>}</NodeViewWrapper>
}
export const QuoteNode = Node.create({ name: 'quote_table', group: 'block', atom: true, draggable: true, parseHTML: () => [{ tag: 'div[data-quote]' }], renderHTML: ({ HTMLAttributes }) => ['div', mergeAttributes(HTMLAttributes, { 'data-quote': '' })], addNodeView: () => ReactNodeViewRenderer(QuoteView) })
function ClauseView({ node, deleteNode, editor }: NodeViewProps) {
  const x = useContext(Context), fixed = node.attrs.locked && !x.manages
  return <NodeViewWrapper className="my-3 border-l-2 border-line-strong pl-3"><div contentEditable={false} className="flex items-center gap-1.5 text-xs text-ink-3">{node.attrs.locked && <Lock className="size-3" aria-label="Locked" />}{node.attrs.name || 'Clause'}{fixed && ' · only managers can change it'}{editor.isEditable && <button type="button" aria-label={`Remove clause ${node.attrs.name ?? ''}`} onClick={deleteNode} className="ms-auto rounded p-1 hover:bg-hover"><X className="size-3.5" /></button>}</div><NodeViewContent contentEditable={fixed ? false : undefined} /></NodeViewWrapper>
}
export const ClauseNode = Node.create({ name: 'clause', group: 'block', content: 'block+', defining: true, isolating: true, addAttributes: () => ({ clause_id: { default: null }, name: { default: '' }, locked: { default: false } }), parseHTML: () => [{ tag: 'section[data-clause]' }], renderHTML: ({ HTMLAttributes }) => ['section', mergeAttributes(HTMLAttributes, { 'data-clause': '' }), 0], addNodeView: () => ReactNodeViewRenderer(ClauseView) })
export const PageBreak = Node.create({ name: 'page_break', group: 'block', atom: true, selectable: true, parseHTML: () => [{ tag: 'div[data-page-break]' }], renderHTML: () => ['div', { 'data-page-break': '', class: 'page-break' }] })

/** Shows variables as chips. The text stays plain, so it survives copy, import and the API. */
const variables = (known: () => Known) => Extension.create({ name: 'variables', addProseMirrorPlugins: () => [new Plugin({ key: new PluginKey('variables'), props: { decorations(state) {
  const out: Decoration[] = [], k = known(); state.doc.descendants((n, pos) => { if (n.isText) for (const m of (n.text ?? '').matchAll(VAR)) { const v = lookup(m[1]!.toLowerCase(), k); out.push(Decoration.inline(pos + m.index, pos + m.index + m[0].length, { class: v === null ? 'var var-missing' : 'var', title: v === null ? 'Nothing to fill this in with yet' : v })) } }); return DecorationSet.create(state.doc, out)
} } })] })
export const extensions = (known: () => Known): AnyExtension[] => [FieldNode, QuoteNode, ClauseNode, PageBreak, variables(known)]
