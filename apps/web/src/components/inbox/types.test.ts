import { describe, expect, it } from 'vitest'
import { inTab, snoozeTimes, type Note } from './types'
const now = Date.parse('2026-05-06T10:00:00Z'); const n = (o: Partial<Note>): Note => ({ id: '1', kind: 'mentioned', title: 't', created_at: '', ...o })
describe('inbox', () => {
  it('sorts notifications into tabs', () => {
    expect(inTab(n({}), 'mentions', now)).toBe(true); expect(inTab(n({ kind: 'assigned' }), 'mentions', now)).toBe(false); expect(inTab(n({ read_at: 'x' }), 'unread', now)).toBe(false)
    const z = n({ snoozed_until: '2026-05-07T09:00:00Z' }); expect(inTab(z, 'all', now)).toBe(false); expect(inTab(z, 'snoozed', now)).toBe(true); expect(inTab(z, 'all', now + 2 * 864e5)).toBe(true)
    expect(inTab(n({ archived_at: 'x' }), 'all', now)).toBe(false); expect(inTab(n({ archived_at: 'x' }), 'archive', now)).toBe(true)
  })
  it('snoozes into the future, and Monday means the next one', () => { const mon = new Date(2026, 4, 4, 20); const t = snoozeTimes(mon); expect(t.every((x) => x.until > mon)).toBe(true); expect(t.map((x) => x.label)).not.toContain('This evening'); expect(t.at(-1)!.until.getDate()).toBe(11); expect(snoozeTimes(new Date(2026, 4, 3, 9)).at(-1)!.until.getDate()).toBe(4) })
})
