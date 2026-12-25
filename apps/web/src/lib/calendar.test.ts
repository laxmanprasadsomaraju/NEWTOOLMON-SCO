import { describe, expect, it } from 'vitest'
import { absolute, closed, dragged, instant, pieces, relative, sideBySide, spot, type Block, type Day } from './calendar'

const B = 'Europe/Berlin', NY = 'America/New_York'
const block = (start: string, end: string) => ({ id: 'x', kind: 'meeting', title: 'x', start, end }) as Block
describe('time zones', () => {
  it('reads and writes the wall clock', () => {
    expect(spot('2026-07-01T07:30:00Z', B)).toEqual({ date: '2026-07-01', min: 570 }); expect(instant({ date: '2026-07-01', min: 570 }, B).toISOString()).toBe('2026-07-01T07:30:00.000Z')
    expect(spot('2026-03-03T02:00:00Z', NY)).toEqual({ date: '2026-03-02', min: 21 * 60 }); expect(instant({ date: '2026-01-15', min: 540 }, 'Asia/Kolkata').toISOString()).toBe('2026-01-15T03:30:00.000Z')
  })
  it('gets over the change of clocks', () => {
    // 29 March in Berlin: 02:30 doesn't exist, the clock reads 03:30.
    expect(instant({ date: '2026-03-29', min: 150 }, B).toISOString()).toBe('2026-03-29T01:30:00.000Z'); expect(instant({ date: '2026-03-29', min: 60 }, B).toISOString()).toBe('2026-03-29T00:00:00.000Z'); expect(instant({ date: '2026-03-29', min: 540 }, B).toISOString()).toBe('2026-03-29T07:00:00.000Z')
    // 25 October: 02:30 comes twice; the first is still summer time.
    expect(instant({ date: '2026-10-25', min: 150 }, B).toISOString()).toBe('2026-10-25T00:30:00.000Z'); expect(instant({ date: '2026-10-25', min: 240 }, B).toISOString()).toBe('2026-10-25T03:00:00.000Z')
    for (let m = 0; m < 1440; m += 15) for (const d of ['2026-03-08', '2026-11-01']) { const s = spot(instant({ date: d, min: m }, NY), NY); if (!(d === '2026-03-08' && m >= 120 && m < 180)) expect(s).toEqual({ date: d, min: m }) }
  })
})
describe('blocks', () => {
  it('cuts at midnight', () => {
    expect(pieces(block('2026-07-01T20:00:00Z', '2026-07-02T00:00:00Z'), B).map((p) => [p.date, p.from, p.to, p.first, p.last])).toEqual([['2026-07-01', 1320, 1440, true, false], ['2026-07-02', 0, 120, false, true]])
    expect(pieces(block('2026-07-01T20:00:00Z', '2026-07-01T22:00:00Z'), B)).toHaveLength(1)
  })
  it('puts overlapping ones side by side and fills the room beside them', () => {
    const r = sideBySide([{ id: 'a', from: 540, to: 660 }, { id: 'b', from: 540, to: 600 }, { id: 'c', from: 570, to: 600 }, { id: 'd', from: 600, to: 660 }, { id: 'e', from: 700, to: 730 }]); const at = Object.fromEntries(r.map((p) => [p.id, [p.left, p.width]]))
    expect(at.a).toEqual([0, 1 / 3]); expect(at.b).toEqual([1 / 3, 1 / 3]); expect(at.c).toEqual([2 / 3, 1 / 3]); expect(at.d).toEqual([1 / 3, 2 / 3]); expect(at.e).toEqual([0, 1])
    for (const p of r) for (const o of r) if (p.id < o.id && p.from < o.to && o.from < p.to) expect(p.left + p.width <= o.left + 1e-9 || o.left + o.width <= p.left + 1e-9).toBe(true)
  })
  it('counts a very short one as tall as it is drawn', () => { const r = sideBySide([{ from: 540, to: 545 }, { from: 550, to: 600 }]); expect(r.map((p) => p.width)).toEqual([0.5, 0.5]) })
  it('drags in steps of a quarter of an hour', () => {
    expect(dragged(545, 605, 'move', 22)).toEqual([570, 630]); expect(dragged(540, 600, 'end', 1000)).toEqual([540, 1605]); expect(dragged(540, 600, 'end', -300)).toEqual([540, 555]); expect(dragged(540, 600, 'start', 300)).toEqual([585, 600])
    expect(relative(absolute({ date: '2026-07-02', min: 30 }, '2026-07-01'), '2026-07-01')).toEqual({ date: '2026-07-02', min: 30 }); expect(relative(-15, '2026-07-01')).toEqual({ date: '2026-06-30', min: 1425 })
  })
  it('shades what lies outside the working day', () => { const d = { expected: 8, day_start: '09:00' } as Day; expect(closed(d)).toEqual([[0, 540], [1080, 1440]]); expect(closed({ ...d, expected: 0 })).toEqual([[0, 1440]]) })
})
