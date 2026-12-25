import { expect, it } from 'vitest'
import { squares } from './shapes'
it('fills the space in proportion and never overlaps', () => {
  const v = [6, 6, 4, 3, 2, 2, 1], c = squares(v, 600, 400); expect(c).toHaveLength(7); c.forEach((r, i) => { expect(r.w * r.h).toBeCloseTo((v[i]! / 24) * 240000, 3); expect(r.x + r.w).toBeLessThanOrEqual(600.001); expect(r.y + r.h).toBeLessThanOrEqual(400.001); expect(Math.max(r.w / r.h, r.h / r.w)).toBeLessThan(4) })
  for (let i = 0; i < c.length; i++) for (let j = i + 1; j < c.length; j++) { const [a, b] = [c[i]!, c[j]!]; expect(a.x + a.w <= b.x + 0.001 || b.x + b.w <= a.x + 0.001 || a.y + a.h <= b.y + 0.001 || b.y + b.h <= a.y + 0.001).toBe(true) }
  expect(squares([0], 10, 10)).toEqual([{ x: 0, y: 0, w: 0, h: 0 }]); expect(squares([], 10, 10)).toEqual([])
})
