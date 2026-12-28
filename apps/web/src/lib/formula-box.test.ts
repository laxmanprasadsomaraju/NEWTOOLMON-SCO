import { describe, expect, it } from 'vitest'
import { stepsOver, around, firstHole, keyFor, match, nextHole, put, suits, typing, unit, written, type Fn } from './formula-box'
const slot = (name: string, kind: string, p = {}) => ({ name, kind, optional: false, repeats: false, ...p })
const fn = (name: string, slots: Fn['slots']): Fn => ({ name, group: '', gives: 'any', slots, does: '', example: '', totals: false, also: [] })
const DIFF = fn('DATE_DIFF', [slot('from', 'date'), slot('to', 'date'), slot('unit', 'unit')]), IF = fn('IF', [slot('condition', 'yes_no'), slot('then', 'any'), slot('else', 'any', { optional: true })]), SWITCH = fn('SWITCH', [slot('value', 'any'), slot('case', 'any'), slot('then', 'number', { repeats: true })]), all = [DIFF, IF, SWITCH]
describe('the formula box', () => {
  it('knows the slot the cursor stands in, through brackets, texts and names', () => {
    const at = (t: string) => { const i = t.indexOf('|'), r = around(t.replace('|', ''), i, all); return r && `${r.fn.name} ${r.slot?.name}` }
    expect(at('DATE_DIFF(|')).toBe('DATE_DIFF from'); expect(at('IF({a, (b} = ")", DATE_DIFF({x}, |')).toBe('DATE_DIFF to'); expect(at('IF((1 + 2) > 1, |')).toBe('IF then'); expect(at('IF(1, (2 + |')).toBeNull(); expect(at('IF(1, 2) + |')).toBeNull(); expect(at('SWITCH(1, 2, 3, |')).toBe('SWITCH case'); expect(at('switch(1, 2, 3, 4, |')).toBe('SWITCH then')
  })
  it('sees what is being typed, and not what stands in quotes', () => {
    expect(typing('1 + dat', 7)).toEqual({ from: 4, to: 7, q: 'dat', field: false }); expect(typing('{Client › O', 11)).toMatchObject({ from: 0, q: 'Client › O', field: true }); expect(typing('{Cl}', 3)).toEqual({ from: 0, to: 4, q: 'Cl', field: true }); expect(typing('"dat', 4)).toBeNull(); expect(typing('IF(', 3)).toBeNull(); expect(typing('{Name}', 6)).toBeNull()
  })
  it('puts slots in place and goes from one to the next', () => {
    expect(written(DIFF)).toBe('DATE_DIFF(‹from›, ‹to›, "days")'); expect(written(IF)).toBe('IF(‹condition›, ‹then›)')
    const e = put('1 + da', { from: 4, to: 6 }, written(DIFF)); expect(e.text.slice(e.select.from, e.select.to)).toBe('‹from›')
    const f = put(e.text, e.select, '{Start}'), n = nextHole(f.text, f.select.to)!; expect(f.text.slice(n.from, n.to)).toBe('‹to›'); expect(firstHole(f.text)?.name).toBe('to'); expect(nextHole('1 + 2', 0)).toBeNull()
  })
  it('steps over a closing bracket only when nothing is left open', () => { expect(stepsOver('SUM({a})', 7, 7)).toBe(true); expect(stepsOver('((1)', 3, 3)).toBe(false); expect(stepsOver('1 + 2', 3, 3)).toBe(false); expect(stepsOver('LEN(")")', 5, 5)).toBe(false) })
  it('offers what fits first', () => { expect(suits('date', 'date')).toBe(2); expect(suits('number', 'date')).toBe(0); expect(suits('person', 'text')).toBe(2); expect(match('Client › Owner', 'ow')).toBe(2); expect(match('Owner', 'x')).toBe(0) })
  it('counts letters the way the engine does, and makes keys', () => { expect(unit('😀 a', 2)).toBe(3); expect(keyFor('Days late!', [])).toBe('days_late'); expect(keyFor('Margin', ['margin'])).toBe('margin_2'); expect(keyFor('2nd', [])).toBe('f_2nd'); expect(keyFor('利益', [])).toBe('formula') })
})
