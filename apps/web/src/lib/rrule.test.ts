import { expect, it } from 'vitest'
import { ruleText } from './rrule'
it('describes repeating rules', () => {
  expect(ruleText({ freq: 'daily' })).toBe('Every day'); expect(ruleText({ freq: 'weekly', interval: 2, weekday: 1 })).toBe('Every 2 weeks on Monday')
  expect(ruleText({ freq: 'monthly', day: 31 })).toBe('Every month on day 31, or the last day'); expect(ruleText({ freq: 'yearly', interval: 1 })).toBe('Every year'); expect(ruleText(null)).toBe('No schedule')
})
