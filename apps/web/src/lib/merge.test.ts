import { getSchema } from '@tiptap/core'
import { TableKit } from '@tiptap/extension-table'
import TaskItem from '@tiptap/extension-task-item'
import TaskList from '@tiptap/extension-task-list'
import type { Node } from '@tiptap/pm/model'
import { Transform } from '@tiptap/pm/transform'
import StarterKit from '@tiptap/starter-kit'
import { describe, expect, it } from 'vitest'
import { merge, steps } from './merge'

const s = getSchema([StarterKit, TaskList, TaskItem.configure({ nested: true }), TableKit])
type J = { type: string; attrs?: object; marks?: object[]; text?: string; content?: J[] }
const t = (text: string, ...m: string[]): J => ({ type: 'text', text, ...(m.length ? { marks: m.map((type) => ({ type })) } : {}) }), p = (...c: (J | string)[]): J => ({ type: 'paragraph', content: c.filter(Boolean).map((x) => (typeof x === 'string' ? t(x) : x)) }), h = (x: string): J => ({ type: 'heading', attrs: { level: 2 }, content: [t(x)] })
const task = (x: string, checked = false): J => ({ type: 'taskItem', attrs: { checked }, content: [p(x)] }), tasks = (...c: J[]): J => ({ type: 'taskList', content: c }), row = (...c: string[]): J => ({ type: 'tableRow', content: c.map((x) => ({ type: 'tableCell', content: [p(x)] })) }), table = (...content: J[]): J => ({ type: 'table', content })
const doc = (...content: J[]) => { const n = s.nodeFromJSON({ type: 'doc', content }); n.check(); return n }
const text = (n: Node) => { const out: string[] = []; n.forEach((c) => { out.push(c.textContent) }); return out }
const both = (b: Node, m: Node, th: Node) => { const r = merge(b, m, th); r.check(); return r }

describe('two people in one text', () => {
  it('keeps edits in different blocks and in the same line', () => {
    expect(text(both(doc(p('One'), p('Two')), doc(p('One more'), p('Two')), doc(p('One'), p('Two'), p('Three'))))).toEqual(['One more', 'Two', 'Three'])
    expect(text(both(doc(p('We start on Monday')), doc(p('We start on Monday morning')), doc(p('Then we start on Monday'))))).toEqual(['Then we start on Monday morning'])
    expect(text(both(doc(p('We start on Monday')), doc(p('We start on Friday')), doc(p('We all start on Monday'))))).toEqual(['We all start on Friday'])
  })
  it('gives two people writing in the same empty line a line each', () => expect(text(both(doc(p()), doc(p('Mine')), doc(p('Theirs'))))).toEqual(['Theirs', 'Mine']))
  it('keeps what somebody wrote in a block that somebody else removed, either way round', () => {
    const b = doc(p('Keep'), p('Budget is open')), w = doc(p('Keep'), p('Budget is open until May')), gone = doc(p('Keep')); expect(text(both(b, w, gone))).toEqual(['Keep', 'Budget is open until May']); expect(text(both(b, gone, w))).toEqual(['Keep', 'Budget is open until May'])
    expect(text(both(b, doc(p('Keep')), b))).toEqual(['Keep'])
  })
  it('joins formatting with typing', () => {
    const r = both(doc(p('A plain word')), doc(p('A ', t('plain', 'bold'), ' word')), doc(p('A plain word here'))); expect(r.eq(doc(p('A ', t('plain', 'bold'), ' word here')))).toBe(true)
    expect(both(doc(p('Goals')), doc(h('Goals')), doc(p('Goals 2027'))).eq(doc(h('Goals 2027')))).toBe(true)
    expect(both(doc(p('word')), doc(p(t('word', 'bold'))), doc(p(t('word', 'italic')))).eq(doc(p(t('word', 'bold', 'italic'))))).toBe(true)
  })
  it('ticks one task while another is written', () => expect(both(doc(tasks(task('Call'), task('Mail'))), doc(tasks(task('Call', true), task('Mail'))), doc(tasks(task('Call Ana'), task('Mail'), task('Pay')))).eq(doc(tasks(task('Call Ana', true), task('Mail'), task('Pay'))))).toBe(true))
  it('fills two cells of a table and adds a row', () => expect(both(doc(table(row('a', 'b'))), doc(table(row('a', 'b mine'))), doc(table(row('a theirs', 'b'), row('c', 'd')))).eq(doc(table(row('a theirs', 'b mine'), row('c', 'd'))))).toBe(true))
  it('counts the same addition once', () => expect(text(both(doc(h('x')), doc(h('x'), p()), doc(h('x'), p())))).toEqual(['x', '']))
  it('leaves a cursor in place when others write around it', () => {
    const b = doc(p('First'), p('Second line')), tr = new Transform(b); steps(tr, doc(p('First one'), p('New'), p('A second line'))); expect(tr.mapping.map(12)).toBeGreaterThan(12)
    const q = new Transform(doc(p('Hello world'))); steps(q, doc(p('Hello brave world'))); expect([q.mapping.map(3), q.mapping.map(10)]).toEqual([3, 16])
  })
})

/** Many random edits, always the same ones: a failure can be repeated. */
let seed = 7; const rnd = (n: number) => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return (seed >> 8) % n }
const WORDS = ['budget', 'plan', 'client', 'review', 'a', 'on', 'Monday', '😀', 'next'], words = () => Array.from({ length: rnd(6) }, () => WORDS[rnd(WORDS.length)]).join(' ')
const block = (): J => { const w = words(); return [() => p(w), () => p(w && t(w, 'bold'), ' x'), () => (w ? h(w) : p()), () => tasks(task(w, !rnd(2)), task(words())), () => table(row(w, words()), row(words(), 'z')), () => ({ type: 'horizontalRule' }), () => ({ type: 'codeBlock', content: [t(`x${w}`)] })][rnd(7)]!() }
function edit(n: Node, k: number): Node {
  let j = n.toJSON() as J
  for (; k > 0; k--) { const c = [...j.content!], i = rnd(c.length); const what = rnd(4); if (what === 0) c.splice(i, 0, block()); else if (what === 1 && c.length > 1) c.splice(i, 1); else if (what === 2) c[i] = block(); else { const texts: J[] = []; const find = (x: J) => { if (x.text) texts.push(x); x.content?.forEach(find) }; const copy = JSON.parse(JSON.stringify(c)) as J[]; copy.forEach(find); const x = texts[rnd(texts.length || 1)]; if (x) { const l = [...x.text!], at = rnd(l.length); l.splice(at, rnd(3), ...[...`${words()}q`]); x.text = l.join('') } c.splice(0, c.length, ...copy) } j = { ...j, content: c } }
  return doc(...j.content!)
}
describe('thousands of random edits', () => {
  it('one side alone wins whole, results are valid, and small steps lead there', () => {
    for (let i = 0; i < 3000; i++) {
      const b = doc(...Array.from({ length: 1 + rnd(6) }, block)), m = edit(b, rnd(4)), th = edit(b, rnd(4))
      if (!merge(b, m, b).eq(m) || !merge(b, b, th).eq(th) || !merge(b, m, m).eq(m)) throw new Error(`round ${i}: one side alone was changed`)
      const r = both(b, m, th), tr = new Transform(m); steps(tr, r); if (!tr.doc.eq(r)) throw new Error(`round ${i}: steps lead elsewhere`); tr.doc.check()
    }
  }, 30_000)
  it('three people end with the same text, whatever arrives when', () => {
    for (let round = 0; round < 200; round++) {
      let at = doc(p('Start')), v = 1; const who = [0, 1, 2].map(() => ({ base: at, v: 1, mine: at }))
      const pull = (w: (typeof who)[0]) => { if (w.v < v) { w.mine = both(w.base, w.mine, at); w.base = at; w.v = v } }, save = (w: (typeof who)[0]) => { pull(w); if (!w.mine.eq(at)) { at = w.mine; v++ } w.base = at; w.v = v }
      for (let i = 0; i < 12; i++) { const w = who[rnd(3)]!; const what = rnd(3); if (what === 0) w.mine = edit(w.mine, 1); else if (what === 1) pull(w); else save(w) }
      who.forEach(save); who.forEach(pull); if (!who.every((w) => w.mine.eq(at))) throw new Error(`round ${round}: different texts`)
    }
  }, 30_000)
})
