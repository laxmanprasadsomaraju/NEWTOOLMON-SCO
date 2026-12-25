import { expect, it } from 'vitest'
import { datesIn } from './format'
it('writes the dates inside a text the way people do, and leaves the rest alone', () => {
  expect(datesIn('2026-12-16 to 2026-12-18 · Ana')).toBe('16 Dec 2026 to 18 Dec 2026 · Ana')
  for (const same of ['Version 2026-13-45', 'Part 12026-12-161', 'No date', '']) expect(datesIn(same)).toBe(same)
  expect(datesIn(null)).toBe('')
})
