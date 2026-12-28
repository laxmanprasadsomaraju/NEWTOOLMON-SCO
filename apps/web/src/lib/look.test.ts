import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { around, asked, back, begin, clean, contrast, faint, forth, linesOf, painter, PALETTES, PAPER, places, step, ticks, visible, written } from './look'

describe('look', () => {
  it('has the palettes the engine knows', () => { const rs = readFileSync(join(process.cwd(), '../../crates/server/src/insight/look.rs'), 'utf8'); for (const [k, p] of Object.entries(PALETTES)) expect(rs).toContain(`("${k}", "${p.label}", "${p.about}")`) })
  it('has palettes that stand out from the page', () => { for (const [k, p] of Object.entries(PALETTES)) p.colors.forEach((l, d) => l.forEach((c) => expect(contrast(c, PAPER[d]!), `${k} ${c}`).toBeGreaterThanOrEqual(k === 'one' ? 2 : 3))) })
  it('keeps a value on its colour when others go', () => { const all = places(['a', 'b', 'c'], ['a', 'b', 'c'], 6), few = places(['c'], ['a', 'b', 'c'], 6); expect(few.get('c')).toBe(all.get('c')); expect(places(['x', 'b'], ['a', 'b'], 6).get('x')).toBe(2); expect(new Set(places(['p', 'q', 'r'], ['a', 'b'], 3).values()).size).toBe(3) })
  it('takes the picked colour first, then a rule, then the status, then the palette', () => {
    const p = painter({ values: { a: '#112233' }, rules: [{ op: 'gt', value: 10, color: '#cc0000' }] }, { values: { b: '#445566' } }, false, false)
    expect(p({ raw: 'a', value: 99 })).toBe('#112233'); expect(p({ raw: 'b', value: 99 })).toBe('#445566'); expect(p({ raw: 'c', value: 99 })).toBe('#cc0000'); expect(p({ raw: 'c', value: 1, own: '#1f9d57' })).toBe('#1f9d57'); expect(p({ raw: 'c', value: 1 })).toBe(PALETTES.standard.colors[0][0])
    expect(painter({ color_by: 'group' }, {}, false, false)({ raw: 'c', place: 2, own: '#1f9d57' })).toBe(PALETTES.standard.colors[0][2]); expect(painter({ color: '#123456' }, {}, false, false)({ raw: 'c' })).toBe('#123456')
  })
  it('keeps a picked colour visible and says when it is faint', () => { expect(contrast(visible('#ffffff', false), '#ffffff')).toBeGreaterThanOrEqual(1.6); expect(visible('#2f7de1', false)).toBe('#2f7de1'); expect(faint('#ffff00')).toContain('light'); expect(faint('#101010')).toContain('dark'); expect(faint('#2f7de1')).toBeNull() })
  it('writes figures the way they were asked for', () => { expect(written(1234567, 'number', 'EUR', { compact: true })).toBe('1.2M'); expect(written(12.345, 'number', 'EUR', { decimals: 1 })).toBe('12.3'); expect(written(5, 'number', 'EUR', { prefix: '~', suffix: 'pcs' })).toBe('~5 pcs'); expect(written(95, 'minutes', 'EUR')).toBe('1:35'); expect(written(null, 'number', 'EUR')).toBe('–'); expect(written(12, 'percent', 'EUR', { decimals: 1 })).toBe('12.0%') })
  it('works out lines from the figures', () => { expect(linesOf([{ of: 'average' }, { of: 'median', label: 'Half' }, { value: 3 }, { value: NaN }], [1, 2, 9])).toEqual([{ value: 4, label: 'Average', color: undefined }, { value: 2, label: 'Half', color: undefined }, { value: 3, label: '', color: undefined }]) })
  it('asks the engine only for what changes the answer', () => { expect(asked({ palette: 'vivid', values: { a: '#112233' }, labels: { show: 'all' } })).toBeUndefined(); expect(asked({ top: 3, columns: [{ key: 'a', width: 90, label: 'A' }] })).toEqual({ top: 3, columns: [{ key: 'a', label: 'A' }] }); expect(clean({ a: '', b: { c: undefined }, d: false })).toEqual({ d: false }) })
  it('goes back and forth', () => { let h = step(step(begin(1), 2), 3); h = back(h); expect(h.now).toBe(2); h = forth(h); expect(h.now).toBe(3); h = step(back(h), 9); expect(forth(h).now).toBe(9); expect(step(h, 9)).toBe(h) })
})
describe('columns and series', () => {
  it('names, moves and hides columns without losing the others', async () => { /* loads the whole table, which takes a while on a busy machine */ const { withColumn, moved } = await import('@/components/data-table'), cols = [{ key: 'a' }, { key: 'b' }, { key: 'c' }]; const l = withColumn(undefined, cols, 'b', { label: 'Client' }); expect(l.columns).toEqual([{ key: 'a' }, { key: 'b', label: 'Client' }, { key: 'c' }]); const m = moved(l, cols, 'b', -1); expect(m.columns!.map((c) => c.key)).toEqual(['b', 'a', 'c']); expect(moved(m, cols, 'b', -1).columns).toEqual(m.columns); expect(withColumn(m, cols, 'b', { label: '' }).columns![0]).toEqual({ key: 'b' }) }, 30_000)
  it('never uses a colour twice', async () => { const { seats } = await import('./look'); for (const dark of [false, true]) { const s = seats({ most_series: 12 }, dark); expect(new Set(s).size).toBe(12) } expect(seats({ palette: 'own', own: ['#112233'] }, false)).toHaveLength(6) })
  it('makes round steps for an axis', async () => { expect(ticks(0, 900)).toEqual([0, 200, 400, 600, 800]); expect(ticks(-1, 1, 4)).toEqual([-1, -0.5, 0, 0.5, 1]) })
})

describe('steps along an axis', () => {
  it('counts time in whole hours', () => { expect(ticks(0, 2200, 4, 'minutes')).toEqual([0, 600, 1200, 1800]); expect(around(0, 2200, 4, 'minutes')).toEqual([0, 600, 1200, 1800, 2400]); expect(ticks(0, 50000, 5, 'minutes').every((x) => x % 60 === 0)).toBe(true) })
  it('counts everything else in ones, twos and fives', () => { expect(ticks(0, 9, 4)).toEqual([0, 2.5, 5, 7.5]); expect(around(-3, 12, 5)).toEqual([-5, 0, 5, 10, 15]) })
})
