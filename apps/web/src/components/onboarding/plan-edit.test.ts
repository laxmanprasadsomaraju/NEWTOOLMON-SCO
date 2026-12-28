import { describe, expect, it } from 'vitest'
import { copyStep, did, duplicate, find, move, movePhase, newStep, nudge, redo, start, stepsFrom, undo } from './plan-edit'
import type { Content } from './lib'

const plan = (): Content => ({ phases: [{ id: 'p1', name: 'One', day: 0, steps: ['a', 'b', 'c'].map((id) => newStep({ id, title: id })) }, { id: 'p2', name: 'Two', day: 1, steps: [newStep({ id: 'd', title: 'd' })] }] }), ids = (c: Content) => c.phases.map((p) => p.steps.map((s) => s.title).join('')).join('|')
describe('writing a plan', () => {
  it('moves steps to a number, across phases, and several at once', () => {
    expect(ids(move(plan(), ['a'], 'p1', 2))).toBe('bca|d'); expect(ids(move(plan(), ['c'], 'p2', 0))).toBe('ab|cd'); expect(ids(move(plan(), ['a', 'd'], 'p1', 1))).toBe('badc|'); expect(ids(move(plan(), ['a'], 'p1', 99))).toBe('bca|d')
    expect(ids(nudge(plan(), 'c', 1))).toBe('ab|cd'); expect(ids(nudge(plan(), 'd', -1))).toBe('abcd|'); expect(ids(nudge(plan(), 'a', -1))).toBe('abc|d'); expect(ids(movePhase(plan(), 'p2', 0))).toBe('d|abc')
  })
  it('copies with ids of its own', () => { const c = duplicate(plan(), ['b']); expect(ids(c)).toBe('abbc|d'); expect(new Set(c.phases[0]!.steps.map((s) => s.id)).size).toBe(4); expect(copyStep(newStep({ id: 'x' })).same_as).toBe('x'); expect(find(c, 'b')?.s).toBe(1) })
  it('makes steps of pasted lines', () => {
    const l = stepsFrom('1. Get your laptop\n- [ ] Read the handbook: https://example.com/handbook\n\n• https://www.youtube.com/watch?v=abcd1234'); expect(l.map((s) => [s.kind, s.title])).toEqual([['do', 'Get your laptop'], ['read', 'Read the handbook'], ['watch', 'Watch youtube.com']]); expect(l[1]!.materials![0]!.url).toBe('https://example.com/handbook')
  })
  it('takes back typing in one go and everything else one by one', () => {
    let p = start(plan()); const t = (x: string, n: number, w = 't') => { p = did(p, { phases: [{ ...plan().phases[0]!, name: x }] }, w, n) }; t('O', 1000); t('On', 1200); t('One', 1400); expect(p.back.length).toBe(1); t('Two', 9000); expect(p.back.length).toBe(2)
    p = undo(p); expect(p.now.phases[0]!.name).toBe('One'); p = undo(undo(p)); expect(ids(p.now)).toBe('abc|d'); p = redo(redo(p)); expect(p.now.phases[0]!.name).toBe('Two'); expect(redo(p)).toBe(p)
  })
})
