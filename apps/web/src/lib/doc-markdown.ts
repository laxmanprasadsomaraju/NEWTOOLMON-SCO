/** Rich-text JSON (the shape TipTap and the API share) to Markdown, for export and copy. */
export type RichNode = { type?: string; text?: string; attrs?: Record<string, unknown>; marks?: { type: string; attrs?: Record<string, unknown> }[]; content?: RichNode[] }
const esc = (s: string) => s.replace(/([\\`*_[\]<>])/g, '\\$1')
/** Characters that only mean something at the start of a line. */
const escStart = (s: string) => s.replace(/^(\s*)([-+#])(\s)/, '$1\\$2$3').replace(/^(\s*\d+)\.(\s)/, '$1\\.$2')
function inline(nodes: RichNode[] = []): string {
  return nodes.map((n) => {
    if (n.type === 'hardBreak') return '  \n'
    if (n.type === 'mention') return `@${n.attrs?.label ?? n.attrs?.id ?? ''}`
    if (n.type === 'image') return `![${esc(String(n.attrs?.alt ?? ''))}](${n.attrs?.src ?? ''})`
    if (n.type !== 'text') return inline(n.content)
    const marks = n.marks ?? [], has = (t: string) => marks.some((m) => m.type === t)
    if (has('code')) return `\`${n.text}\``
    // Markdown markers must hug the words, so spaces move outside them.
    const [, pre, body, post] = /^(\s*)([\s\S]*?)(\s*)$/.exec(n.text ?? '')!; if (!body) return n.text ?? ''
    let t = esc(body); if (has('bold')) t = `**${t}**`; if (has('italic')) t = `_${t}_`; if (has('strike')) t = `~~${t}~~`
    const link = marks.find((m) => m.type === 'link'); if (link) t = `[${t}](${link.attrs?.href ?? ''})`
    return pre + t + post
  }).join('')
}
const indent = (s: string, pad: string) => s.split('\n').map((l, i) => (i && l ? pad + l : l)).join('\n')
function list(n: RichNode, mark: (item: RichNode, i: number) => string): string { return (n.content ?? []).map((it, i) => { const m = mark(it, i); return m + indent(blocks(it.content, '\n'), ' '.repeat(/^\d/.test(m) ? m.length : 2)) }).join('\n') }
function block(n: RichNode): string {
  switch (n.type) {
    case 'heading': return `${'#'.repeat(Number(n.attrs?.level ?? 1))} ${inline(n.content)}`
    case 'bulletList': return list(n, () => '- ')
    case 'orderedList': return list(n, (_, i) => `${Number(n.attrs?.start ?? 1) + i}. `)
    case 'taskList': return list(n, (it) => `- [${it.attrs?.checked ? 'x' : ' '}] `)
    case 'blockquote': return blocks(n.content).split('\n').map((l) => (l ? `> ${l}` : '>')).join('\n')
    case 'codeBlock': return `\`\`\`${n.attrs?.language ?? ''}\n${(n.content ?? []).map((c) => c.text ?? '').join('')}\n\`\`\``
    case 'horizontalRule': return '---'
    case 'image': case 'text': return inline([n])
    case 'table': { const rows = (n.content ?? []).map((r) => (r.content ?? []).map((c) => blocks(c.content, ' ').replace(/\|/g, '\\|').replace(/\s*\n\s*/g, ' '))); if (!rows.length) return ''; const line = (c: string[]) => `| ${c.join(' | ')} |`; return [line(rows[0]!), line(rows[0]!.map(() => '---')), ...rows.slice(1).map(line)].join('\n') }
    case 'paragraph': return escStart(inline(n.content))
    default: return n.content ? blocks(n.content) : ''
  }
}
const blocks = (nodes: RichNode[] = [], gap = '\n\n') => nodes.map(block).join(gap)
export const toMarkdown = (doc: RichNode | null | undefined, title?: string) => `${title ? `# ${title}\n\n` : ''}${blocks(doc?.content).trim()}\n`
/** Headings for the outline, in order. `index` counts headings only, to find the matching element on the page. */
export function outline(doc: RichNode | null | undefined): { level: number; text: string; index: number }[] {
  const plain = (n: RichNode): string => n.text ?? (n.content ?? []).map(plain).join(''); const out: { level: number; text: string; index: number }[] = []; let i = 0
  const walk = (n: RichNode) => { if (n.type === 'heading') { const text = plain(n).trim(); if (text) out.push({ level: Number(n.attrs?.level ?? 1), text, index: i }); i++ } else n.content?.forEach(walk) }
  if (doc) walk(doc); return out
}
