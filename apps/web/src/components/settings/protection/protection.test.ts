import { expect, it } from 'vitest'
import { POINTS } from '.'
import { say } from './log'
const entry = (x: object) => ({ id: 1, at: '', actor_id: null, actor_name: null, source: 'user', action: 'updated', object_type: 'member', ok: true, erased: false, title: null, data: {}, ip: null, agent: null, token: null, ...x })
it('entries read as sentences', () => {
  expect(say(entry({ action: 'signed_in', object_type: 'session', data: { method: 'sso' } }))).toBe('signed in with single sign-on'); expect(say(entry({ action: 'sign_in_failed', object_type: 'session', data: { reason: 'password' } }))).toBe("couldn't sign in: wrong password")
  expect(say(entry({ title: 'Ada' }))).toBe('updated member Ada'); expect(say(entry({ title: null, redacted: true, object_type: 'board' }))).toBe('updated board something private'); expect(say(entry({ title: 'Ada', erased: true }))).toBe('updated member (erased)'); expect(say(entry({ object_type: 'security_policy' }))).toBe('updated the security rules')
})
it('every point of the checklist speaks of one and of several', () => { for (const p of Object.values(POINTS)) for (const n of [1, 3]) expect(p.todo(n)).toMatch(/\.$/); expect(POINTS.tokens!.todo(1)).toContain('1 token never expires') })
