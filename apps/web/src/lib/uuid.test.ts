import { expect, it } from 'vitest'
import { uuid } from './uuid'
it('makes version 4 ids', () => { const a = Array.from({ length: 500 }, uuid); expect(new Set(a).size).toBe(500); for (const x of a) expect(x).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/) })
