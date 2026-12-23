import { describe, expect, it } from 'vitest'
import { elapsed, goalProgress, krProgress, suggestStatus } from './goals'
import { buildTree } from './tree'
const kr = (start_value: number, target_value: number, current_value: number, kind = 'number', weight = 1) => ({ id: Math.random().toString(), kind, start_value, target_value, current_value, weight })
describe('goals', () => {
  it('measures up, down, yes/no and live values', () => { expect(krProgress(kr(0, 200, 50))).toBe(0.25); expect(krProgress(kr(10, 2, 6))).toBe(0.5); expect(krProgress(kr(0, 100, 400))).toBe(1); expect(krProgress(kr(0, 1, 0, 'boolean'))).toBe(0); expect(krProgress(kr(0, 100, 0), 30)).toBe(0.3) })
  it('rolls sub-goals and weights up, ignoring goals with nothing to measure', () => {
    const [top] = buildTree([{ id: 'a', parent_id: null }, { id: 'b', parent_id: 'a' }, { id: 'c', parent_id: 'a' }])
    expect(goalProgress(top!, new Map([['a', [kr(0, 100, 100, 'number', 3)]], ['b', [kr(0, 100, 0)]]]))).toBe(0.75)
    expect(goalProgress(top!, new Map())).toBeNull()
  })
  it('compares progress with time', () => { const t = elapsed('2026-01-01', '2026-01-11', new Date('2026-01-06')); expect(t).toBe(0.5); expect(suggestStatus(0.45, t)).toBe('on_track'); expect(suggestStatus(0.25, t)).toBe('at_risk'); expect(suggestStatus(0.1, t)).toBe('off_track'); expect(suggestStatus(1, null)).toBe('done') })
})
