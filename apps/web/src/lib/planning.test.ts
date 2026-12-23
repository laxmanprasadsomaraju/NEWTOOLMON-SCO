import { describe as group, expect, it } from 'vitest'
import { cleanRule, describe } from './recurrence'
import { burn, phasesFrom, toTemplate } from './project-template'
import { money, parseDuration } from './format'
import { groupLabel, REPORTS, rowTarget } from './reports'

group('repeat rules', () => {
  it('reads as a sentence', () => { expect(describe({ freq: 'monthly', day: 1 })).toBe('Every month on the 1st'); expect(describe({ freq: 'monthly', day: 13 })).toBe('Every month on the 13th'); expect(describe({ freq: 'monthly', day: 22 })).toBe('Every month on the 22nd'); expect(describe({ freq: 'monthly', day: 31 })).toBe('Every month on the last day'); expect(describe({ freq: 'weekly', interval: 2, weekday: 1 })).toBe('Every 2 weeks on Monday'); expect(describe(null)).toBe('Not set') })
  it('drops what the frequency does not use', () => { expect(cleanRule({ freq: 'monthly', interval: 0, weekday: 3, day: 5 })).toEqual({ freq: 'monthly', interval: 1, day: 5 }); expect(cleanRule({ freq: 'yearly', interval: 900 })).toEqual({ freq: 'yearly', interval: 366 }) })
})
group('project templates', () => {
  const list = [{ name: 'Discovery', offset_days: 0, duration_days: 5, budget_hours: 20 }, { name: 'Launch', offset_days: 30, milestone: true }, { name: ' ' }]
  it('dates phases from the start', () => { const p = phasesFrom(list, '2026-02-26'); expect(p).toHaveLength(2); expect(p[0]).toMatchObject({ start_date: '2026-02-26', due_date: '2026-03-02', budget_hours: 20 }); expect(p[1]).toMatchObject({ start_date: '2026-03-28', due_date: '2026-03-28', is_milestone: true }); expect(phasesFrom(list, null)[0]!.start_date).toBeNull() })
  it('survives a round trip to another date', () => { const back = toTemplate(phasesFrom(list, '2026-02-26'), '2026-02-26'); expect(phasesFrom(back, '2026-06-01')[0]).toMatchObject({ start_date: '2026-06-01', due_date: '2026-06-05' }); expect(back[1]).toMatchObject({ milestone: true, offset_days: 30 }) })
  it('adds hours up in time order', () => expect(burn([{ name: '2026-01-12', hours: 2 }, { name: '2026-01-05', hours: 3 }], 10)).toEqual([{ week: '2026-01-05', hours: 3, budget: 10 }, { week: '2026-01-12', hours: 5, budget: 10 }]))
})
group('reports', () => {
  it('links rows only to records with a page', () => { const id = '0190a000-0000-7000-8000-000000000001'; expect(rowTarget('project', id)).toBe(`/projects/${id}`); expect(rowTarget('month', '2026-01')).toBeNull(); expect(rowTarget('user', id)).toBeNull() })
  it('has unique names and a default grouping', () => { expect(new Set(REPORTS.map((r) => r.name)).size).toBe(REPORTS.length); expect(REPORTS.every((r) => r.by.length)).toBe(true); expect(groupLabel('user')).toBe('Person') })
})
group('typed values', () => { it('reads hours the way people write them', () => { expect(['1h30', '1h 30m', '1:30', '1.5', '90m'].map(parseDuration)).toEqual([90, 90, 90, 90, 90]); expect(parseDuration('1h75')).toBeNull() }); it('never shows minus zero', () => expect(money(-0, 'EUR')).not.toContain('-')) })
