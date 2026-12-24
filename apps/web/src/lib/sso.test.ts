import { expect, it } from 'vitest'
import { ssoProblem } from './sso'
it('only shows our own words', () => { expect(ssoProblem('<b>call 555</b>')).toBe('Single sign-on didn’t work. Try again.'); expect(ssoProblem('inactive')).toMatch(/switched off/); expect(ssoProblem()).toBeNull() })
