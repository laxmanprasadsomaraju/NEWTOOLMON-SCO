import { describe, expect, it } from 'vitest'
import { outline, toMarkdown, type RichNode } from './doc-markdown'
const t = (text: string, ...m: string[]): RichNode => ({ type: 'text', text, marks: m.map((type) => ({ type })) }), p = (...c: RichNode[]): RichNode => ({ type: 'paragraph', content: c })
const doc = (...content: RichNode[]): RichNode => ({ type: 'doc', content })
describe('markdown export', () => {
  it('writes marks around words and escapes literal syntax', () => { expect(toMarkdown(doc(p(t('Hi '), t('there ', 'bold'), t('2*3'))))).toBe('Hi **there** 2\\*3\n'); expect(toMarkdown(doc(p(t('- not a list'))))).toBe('\\- not a list\n') })
  it('nests lists and tasks', () => {
    const li = (...c: RichNode[]): RichNode => ({ type: 'listItem', content: c })
    expect(toMarkdown(doc({ type: 'bulletList', content: [li(p(t('a')), { type: 'orderedList', content: [li(p(t('b')))] }), li(p(t('c')))] }))).toBe('- a\n  1. b\n- c\n')
    expect(toMarkdown(doc({ type: 'taskList', content: [{ type: 'taskItem', attrs: { checked: true }, content: [p(t('done'))] }] }))).toBe('- [x] done\n')
  })
  it('writes tables and code', () => {
    const cell = (s: string): RichNode => ({ type: 'tableCell', content: [p(t(s))] })
    expect(toMarkdown(doc({ type: 'table', content: [{ type: 'tableRow', content: [cell('A'), cell('x|y')] }, { type: 'tableRow', content: [cell('1'), cell('2')] }] }))).toBe('| A | x\\|y |\n| --- | --- |\n| 1 | 2 |\n')
    expect(toMarkdown(doc({ type: 'codeBlock', attrs: { language: 'js' }, content: [{ type: 'text', text: 'a*b' }] }), 'T')).toBe('# T\n\n```js\na*b\n```\n')
  })
  it('builds the outline', () => expect(outline(doc({ type: 'heading', attrs: { level: 1 }, content: [] }, { type: 'heading', attrs: { level: 2 }, content: [t('Plan')] }))).toEqual([{ level: 2, text: 'Plan', index: 1 }]))
  it('survives an empty doc', () => { expect(toMarkdown(null)).toBe('\n'); expect(outline({})).toEqual([]) })
})
