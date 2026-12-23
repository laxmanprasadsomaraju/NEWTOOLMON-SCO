import { expect, it } from 'vitest'
import { safeNext } from './next-url'
it('only ever returns to this site', () => {
  expect(safeNext('/boards/1?view=2')).toBe('/boards/1?view=2')
  for (const bad of [null, '', 'https://evil.example', '//evil.example', '/\\evil.example', '/\t/evil.example', 'javascript:alert(1)', '/login?next=/login']) expect(safeNext(bad)).toBe('/home')
})
