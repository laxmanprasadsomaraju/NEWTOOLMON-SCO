import { expect, it } from 'vitest'
import { statusOf, until } from './presence'
it('shows approved time off first, then a status that has not run out', () => {
  const now = Date.parse('2026-05-04T10:00:00Z')
  expect(statusOf({}, now)).toBeNull()
  expect(statusOf({ status: { kind: 'busy', note: ' Budget ', until: '2026-05-04T11:00:00Z' } }, now)?.text).toBe('In a meeting: Budget')
  expect(statusOf({ status: { kind: 'busy', until: '2026-05-04T09:00:00Z' } }, now)).toBeNull()
  expect(statusOf({ status: { kind: 'busy' }, away_until: '2026-05-08' }, now)?.text).toMatch(/^Away until/)
})
it('ends a week on its Sunday, also when it is Sunday', () => {
  expect(new Date(until('week', new Date(2026, 4, 6, 9))!).getDate()).toBe(10)
  expect(new Date(until('week', new Date(2026, 4, 10, 9))!).getDate()).toBe(10)
  expect(until('')).toBeNull()
})
