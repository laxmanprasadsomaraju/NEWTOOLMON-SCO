import { expect, it } from 'vitest'
import { roleAccess } from './access'
import { allowed, SECTIONS } from './nav'
const find = (k: string) => SECTIONS.flatMap((s) => s.links).find((l) => l.key === k)!
it('shows each role the settings it can use', () => {
  expect(allowed(find('profile'), 'guest')).toBe(true); expect(allowed(find('audit'), 'manager')).toBe(false); expect(allowed(find('members'), 'manager')).toBe(true); expect(allowed(find('audit'), 'owner')).toBe(true); expect(allowed(find('members'))).toBe(false)
})
it('explains what a role can do, as the engine decides it', () => {
  expect(roleAccess('manager', 'admin')).toBe('read'); expect(roleAccess('member', 'finance')).toBe('none'); expect(roleAccess('viewer', 'projects')).toBe('read'); expect(roleAccess('member', 'agreements')).toBe('write'); expect(roleAccess('viewer', 'agreements')).toBe('read'); expect(roleAccess('guest', 'work')).toBe('none')
})
