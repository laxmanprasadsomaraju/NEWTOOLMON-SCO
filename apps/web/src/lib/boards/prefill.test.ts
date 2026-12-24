import { expect, it } from 'vitest'
import { prefilled, prefillUrl } from './prefill'
const opts = [{ id: 'a', label: 'Bug', color: '#111111' }, { id: 'b', label: 'Idea & wish', color: '#222222' }]
const c = (type: string, settings = {}) => ({ key: type, label: `Your ${type}`, col: { key: type, name: type, type: type as 'text', settings } })
const qs = [{ key: 'name', label: 'Name' }, c('status', { options: opts }), c('dropdown', { options: opts, multiple: true }), c('date'), c('timeline'), c('number'), c('email'), c('checkbox'), c('long_text')]
it('fills in by key or by the words of the question, and ignores what does not fit', () => {
  const r = prefilled(qs, '?NAME=Acme&Your+status=bug&email=nope&number=1.5&people=u1&_hp=x'); expect(r.values).toEqual({ name: 'Acme', status: 'a', number: 1.5 }); expect(r.texts.number).toBe('1.5')
})
it('makes an address that gives the same answers back', () => {
  const v = { name: 'A&B = ü', status: 'b', dropdown: ['a', 'b'], date: { date: '2031-03-31', time: '09:30' }, timeline: { start: '2031-03-01', end: '2031-03-09' }, number: 0.25, email: 'a+b@example.com', checkbox: true, long_text: 'two\nlines' }
  expect(prefilled(qs, new URL(prefillUrl('https://x.test/f/t', qs, v)).search).values).toEqual(v); expect(prefillUrl('https://x.test/f/t', qs, {})).toBe('https://x.test/f/t')
})
