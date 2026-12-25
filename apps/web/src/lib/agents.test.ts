import { expect, test } from 'vitest'
import { byWhom, inWords, levelOf, plain, sayOf, setAct, setArea, blankRules, type Words } from './agents'
const w: Words = { view: ['Work', 'Clients', 'Money', 'Time'], create: ['Work', 'Clients', 'Time'], change: ['Work', 'Clients'], delete: ['Work'], hidden: ['Settings'], alone: [], asks: ['Delete'], never: ['Export'] }
test('each area stands once, under the most it may do there', () => expect(inWords(w).map((l) => [l.key, l.text])).toEqual([['view', 'Money'], ['create', 'Time'], ['change', 'Clients'], ['delete', 'Work'], ['asks', 'Delete'], ['hidden', 'Settings']]))
test('long lists are cut', () => expect(inWords({ ...w, hidden: ['a', 'b', 'c'] }, 2).at(-1)!.text).toBe('a, b and 1 more'))
test('what is not named is closed', () => { const r = setAct(setArea(blankRules, 'crm', 'view'), 'send', 'ask'); expect([levelOf(r, 'crm'), levelOf(r, 'work'), sayOf(r, 'send'), sayOf(r, 'money')]).toEqual(['view', 'none', 'ask', 'no']); expect(blankRules.areas).toEqual({}) })
test('values read as words', () => { expect(plain(null)).toBe('nothing'); expect(plain(['a', 2])).toBe('a, 2'); expect(plain({ city: 'Bonn' })).toBe('city: Bonn') })
test('an agent is named with its person', () => expect([byWhom('Planner', 'Ann'), byWhom(null, 'Ann'), byWhom(null, null)]).toEqual(['Planner for Ann', 'Ann', 'Keystead']))
