import { expect, it } from 'vitest'
import { lostAddress } from './record-url'
const id = '0b1c2d3e-0000-4000-8000-0123456789ab'
it('opens a record under its list and nothing else', () => {
  expect(lostAddress(['deals', id])).toBe(`/deals?deal=${id}`); expect(lostAddress(['invoices', id])).toBe(`/documents/${id}`)
  for (const x of [['deals', 'x'], ['deals'], ['nothing', id], ['deals', id, 'more'], ['deals', `//evil.example/${id}`]]) expect(lostAddress(x)).toBeNull()
})
