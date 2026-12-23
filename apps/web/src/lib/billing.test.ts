import { expect, it } from 'vitest'
import { blankLine, mergeLines, parseNum, totals } from './billing'

it('reads one thousands comma as thousands', () => { expect(parseNum('1,500')).toBe(1500); expect(parseNum('12,50')).toBe(12.5); expect(parseNum('0,5')).toBe(0.5); expect(parseNum('0,125')).toBe(0.125) })
it('prices ten minutes exactly', () => { expect(totals([blankLine({ quantity: 0.16666667, unit_price: 150 })], 0).total).toBe(25) })
it('keeps both people’s changes to the same lines', () => {
  const l = (p: object) => blankLine({ name: 'A', unit_price: 99, ...p }), base = [l({ id: '1' }), l({ id: '2' }), l({ id: '3' })]
  const mine = [{ ...base[0]!, quantity: 4 }, base[1]!, l({ name: 'Mine' })], theirs = [l({ id: '1', unit_price: 500 }), l({ id: '3' }), l({ id: '4', name: 'Theirs' })]
  const out = mergeLines(base, mine, theirs)
  expect(out.map((x) => [x.id, x.name, x.quantity, x.unit_price])).toEqual([['1', 'A', 4, 500], [undefined, 'Mine', 1, 99], ['4', 'Theirs', 1, 99]]); expect(out[0]!.key).toBe(mine[0]!.key)
})
