import { describe, expect, it } from 'vitest'
import { onMap, sheetChanges, columns, search, undo, type Change, type CTable, type Lineage } from './context'
const l: Lineage = { ref: 'b', name: 'B', nodes: ['form', 'a', 'b', 'm', 'r', 'lost'].map((id) => ({ id, kind: 'field', name: id })), edges: [{ from: 'form', to: 'a', how: '' }, { from: 'a', to: 'b', how: '' }, { from: 'b', to: 'm', how: '' }, { from: 'm', to: 'r', how: '' }] }
const t = (name: string, about = ''): CTable => ({ ref: name, kind: 'board', name, row: 'Item', url: '', weight: 0, about })
describe('context', () => {
  it('puts what comes before on the left and after on the right', () => { const c = Object.fromEntries(columns(l).map((x) => [x.n.id, x.col])); expect(c.b).toBe(0); expect(c.a).toBe(-1); expect(c.form).toBe(-2); expect(c.m).toBe(1); expect(c.lost).toBeUndefined() })
  it('ends when things go in a circle', () => { expect(columns({ ...l, edges: [...l.edges, { from: 'r', to: 'a', how: '' }] }).length).toBe(5) })
  it('finds by name before description', () => { const l = [t('Orders', 'deals we won'), t('Deals'), t('Old deals')]; expect(search(l, 'deals').map((x) => x.name)).toEqual(['Deals', 'Old deals', 'Orders']); expect(search(l, 'nothing')).toEqual([]); expect(search(l, ' ')).toBe(l) })
  it('takes back a first text only while it is there', () => { const h = (action: string, before: Change['before'] = null) => ({ note_id: 'n', action, before }) as Change; const a = h('added'), b = h('changed', { body: 'x' }); expect(undo([b, a], a)).toBe('remove'); expect(undo([b, a], b)).toBe('restore'); expect(undo([h('removed', { body: 'x' }), a], a)).toBeNull(); expect(undo([], h('certified'))).toBeNull() })
  it('brings back what was removed, except formulas', () => { const h = (kind: string, action: string, before: Change['before'] = null) => ({ note_id: null, kind, action, before }) as Change; expect(undo([], h('table', 'removed', { title: 'x' }))).toBe('restore'); expect(undo([], h('table', 'added'))).toBeNull(); expect(undo([], h('formula', 'changed', { formula: '1' }))).toBe('restore'); expect(undo([], h('formula', 'removed', { formula: '1' }))).toBeNull() })
})

describe('many at once', () => {
  const list = [{ ref: 'deals', body: 'Work', also: ['chances'], owner: { id: 'u1', name: 'Ann' }, certified: { by: 'Ann' } }, { ref: 'tasks' }]
  it('sends only what is another than before', () => {
    expect(sheetChanges(list, {})).toEqual([]); expect(sheetChanges(list, { deals: { body: 'Work ', also: 'chances, ', owner: 'u1', certified: true } })).toEqual([])
    expect(sheetChanges(list, { deals: { also: 'chances, leads', owner: null }, tasks: { body: 'To do' } })).toEqual([{ ref: 'deals', synonyms: ['chances', 'leads'], owner_id: null }, { ref: 'tasks', body: 'To do' }])
  })
  it('agrees to a changed text only when it was ticked', () => {
    expect(sheetChanges(list, { deals: { body: 'Else' } })).toEqual([{ ref: 'deals', body: 'Else' }]); expect(sheetChanges(list, { deals: { body: 'Else', certified: true } })).toEqual([{ ref: 'deals', body: 'Else', certified: true }]); expect(sheetChanges(list, { deals: { certified: false } })).toEqual([{ ref: 'deals', certified: false }])
  })
})
describe('the picture', () => {
  const t = (ref: string, kind: 'business' | 'outside', rows = 0) => ({ ref, kind, name: ref, row: ref, url: '', weight: 0, rows }), l = (from: string, to: string, id?: string) => ({ from, to, name: 'x', cardinality: 'many_one', id }), d = { tables: [t('deals', 'business', 3), t('rooms', 'business'), t('goals', 'business'), t('outside:a:b', 'outside')], links: [l('deals', 'rooms'), l('outside:a:b', 'goals', '1')] }
  it('leaves out what is empty and unlinked, unless asked for or next to the chosen one', () => {
    expect(onMap(d, '', false, null).nodes.map((n) => n.ref)).toEqual(['deals', 'goals', 'outside:a:b']); expect(onMap(d, '', false, 'deals').nodes.map((n) => n.ref)).toContain('rooms'); expect(onMap(d, '', true, null).edges).toHaveLength(2); expect(onMap(d, 'rooms', false, null).nodes.map((n) => n.ref)).toEqual(['rooms'])
  })
})
