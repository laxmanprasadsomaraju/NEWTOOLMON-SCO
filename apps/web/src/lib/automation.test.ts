import { describe, expect, it } from 'vitest'
import { phrase, prefill, problem, stepBoard, tidy, type Catalog, type Draft } from './automation'
import type { BoardDef } from './fields'
const c: Catalog = { recipes: [], triggers: [{ type: 'status_changed', label: 'Status changes', group: '', scope: 'board', fields: [{ name: 'column', type: 'column', label: 'Status column', column_types: ['status'] }, { name: 'to', type: 'status_value', label: 'To' }] }], actions: [{ type: 'create_item', label: 'Create an item', group: '', scope: 'any', fields: [{ name: 'name', type: 'text', label: 'Name', required: true }] }, { type: 'set_status', label: 'Set status', group: '', scope: 'any', fields: [{ name: 'value', type: 'status_value', label: 'To', required: true }] }] }
const def = { board: { id: 'b' }, groups: [], columns: [{ id: '1', key: 'stage', name: 'Stage', type: 'status', settings: { options: [{ id: 'd', label: 'Done' }] } }] } as BoardDef
const d: Draft = { board_id: 'b', name: '', enabled: true, trigger: { type: 'status_changed', to: 'd' }, conditions: {}, actions: [{ type: 'set_status', value: 'd' }] }
describe('automations', () => {
  it('says what is missing', () => { expect(problem(d, c)).toBeNull(); expect(problem({ ...d, board_id: null }, c)).toMatch(/needs a board/); expect(problem({ ...d, actions: [{ type: 'set_status' }] }, c)).toBe('Set status: choose to'); expect(problem({ ...d, actions: [{ type: 'set_status', value: 'd', target: 'created' }] }, c)).toMatch(/no earlier step/) })
  it('follows created items to their board', () => { const s = [{ type: 'create_item', board_id: 'x' }, { type: 'set_status', target: 'created' }, { type: 'set_status' }]; expect([1, 2].map((i) => stepBoard(s, i, 'b'))).toEqual(['x', 'b']) })
  it('reads as a phrase', () => { expect(phrase({ type: 'status_changed', column: 'stage', to: 'd' }, c.triggers[0], def)).toBe('Status changes: Stage to Done'); expect(phrase({ type: 'date_arrives', offset_days: -1 }, { ...c.triggers[0]!, type: 'date_arrives' })).toBe('1 day before a date') })
  it('drops blanks but keeps zero and false', () => expect(tidy({ type: 'a', b: '', c: 0, d: false, e: [], f: {} })).toEqual({ type: 'a', c: 0, d: false }))
  it('fills in the only fitting column', () => expect(prefill({ type: 'status_changed' }, c.triggers[0], def, false)).toEqual({ type: 'status_changed', column: 'stage' }))
})
