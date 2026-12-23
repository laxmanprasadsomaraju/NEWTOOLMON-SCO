import { expect, it } from 'vitest'
import { stamp, visitorOf } from './visitor'
it('believes only the hops we run', () => {
  expect(visitorOf(undefined, '1.1.1.1', 0)).toBe('1.1.1.1'); expect(visitorOf('6.6.6.6', '1.1.1.1', 0)).toBe('1.1.1.1')
  expect(visitorOf('6.6.6.6, 2.2.2.2', '10.0.0.1', 1)).toBe('2.2.2.2'); expect(visitorOf(undefined, '10.0.0.1', 1)).toBe('10.0.0.1')
})
it('never passes on a secret the client sent', () => {
  const h: Record<string, string> = { 'x-proxy-secret': 'guess', 'x-forwarded-for': '6.6.6.6' }; stamp(h, '1.1.1.1', undefined, 0); expect(h).toEqual({ 'x-forwarded-for': '1.1.1.1' })
  stamp(h, '1.1.1.1', 's', 0); expect(h['x-proxy-secret']).toBe('s')
})
