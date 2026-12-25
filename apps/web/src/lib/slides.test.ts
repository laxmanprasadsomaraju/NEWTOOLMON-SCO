import { expect, it } from 'vitest'
import { slides } from './slides'
const b = (id: string, x: number, y: number, w: number, h: number) => ({ id, x, y, w, h })
it('puts every tile on one screen, headings first', () => {
  const s = slides([b('h1', 0, 0, 12, 1), b('a', 0, 1, 6, 4), b('b', 6, 1, 6, 4), b('h2', 0, 5, 12, 1), b('c', 0, 6, 12, 4), b('d', 0, 10, 12, 5)], (id) => id.startsWith('h'))
  expect(s.map((x) => x.map((y) => y.id))).toEqual([['h1', 'a', 'b'], ['h2', 'c'], ['d']]); expect(s[1]![0]!.y).toBe(0); expect(s[1]![1]!.y).toBe(1)
})
