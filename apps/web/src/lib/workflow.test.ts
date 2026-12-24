import { describe, expect, it } from 'vitest'
import { all, blankStep, boardAt, clean, copyOf, editAt, eachOf, find, newId, ROOT, round, span, unmetText, waysOf, type FlowStep } from './workflow'
const n = (id: string, more: object = {}): FlowStep => ({ id, type: 'notify', ...more })
const flow: FlowStep[] = [n('a'), { id: 'if', type: 'if', branches: [{ name: 'Big', conditions: {}, steps: [n('b')] }, { conditions: {}, steps: [] }], else: [{ id: 'each', type: 'for_each', over: 'items', board_id: 'B2', steps: [n('c'), n('d', { target: 'each' })] }] }, n('e')]
describe('a workflow as a tree', () => {
  it('finds steps with what came before and the repeats around them', () => {
    const c = find(flow, 'd')!; expect(c.at).toEqual({ in: 'each', slot: 'steps' }); expect(c.index).toBe(1); expect(c.before.map((s) => s.id)).toEqual(['a', 'if', 'each', 'c']); expect(c.each.map((s) => s.id)).toEqual(['each'])
    expect(find(flow, 'x')).toBeNull(); expect(all(flow).map((s) => s.id)).toEqual(['a', 'if', 'b', 'each', 'c', 'd', 'e'])
  })
  it('changes one list and leaves the rest as it was', () => {
    const f = editAt(flow, { in: 'if', slot: '1' }, (l) => [...l, n('new')]); expect((f[1]!.branches![1]!.steps[0] as FlowStep).id).toBe('new'); expect(f[0]).toBe(flow[0]); expect(flow[1]!.branches![1]!.steps).toEqual([])
    const g = editAt(flow, { in: 'each', slot: 'steps' }, (l) => l.filter((s) => s.id !== 'c')); expect(find(g, 'c')).toBeNull(); expect(find(g, 'b')).not.toBeNull()
    expect(editAt(flow, ROOT, (l) => l.slice(1)).length).toBe(2)
  })
  it('gives new and copied steps ids of their own', () => {
    expect(newId(flow, 'notify')).toBe('notify'); expect(newId([n('notify')], 'notify')).toBe('notify_2')
    const c = copyOf(flow[1]!, flow); const ids = all([...flow, c]).map((s) => s.id); expect(new Set(ids).size).toBe(ids.length); expect(all([c]).length).toBe(all([flow[1]!]).length)
  })
  it('knows which board a step talks about', () => { expect(boardAt(flow, 'd', 'B1')).toBe('B2'); expect(boardAt(flow, 'c', 'B1')).toBe('B1'); expect(eachOf([{ id: 'x', type: 'for_each', over: 'subitems' }], 'B1')).toEqual({ board: 'B1', sub: true }) })
  it('shows a way out of a wait only when it gives up', () => { expect(waysOf(blankStep('wait', []))).toEqual([]); expect(waysOf({ ...blankStep('wait', []), timeout_amount: 2 }).map((w) => w.slot)).toEqual(['timeout']) })
  it('sends no blanks', () => expect(clean({ triggers: [{ type: 'x', to: '' }], conditions: {}, settings: {}, flow: [n('a', { to: null, message: 'hi' })] })).toEqual({ triggers: [{ type: 'x' }], conditions: {}, settings: {}, flow: [n('a', { message: 'hi' })] }))
  it('speaks plainly', () => { expect(span(1, 'working_days')).toBe('1 working day'); expect(span(3, 'days')).toBe('3 days'); expect(round('subs#1/say')).toBe('2'); expect(round('a')).toBeNull(); expect(unmetText({ field: 'points', op: 'gt', value: 5, is: 1 })).toBe('Points is 1, not more than 5') })
})
