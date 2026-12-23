import { describe, expect, it } from 'vitest'
import { sameOrigin } from './same-origin'
const h = (o: Record<string, string>) => new Headers(o)
describe('sameOrigin', () => {
  it('accepts writes from our own pages', () => {
    expect(sameOrigin(h({ 'sec-fetch-site': 'same-origin' }))).toBe(true)
    expect(sameOrigin(h({ origin: 'https://ks.example', host: 'ks.example' }))).toBe(true)
    expect(sameOrigin(h({ origin: 'https://ks.example', host: 'web:3000', 'x-forwarded-host': 'ks.example' }))).toBe(true)
  })
  it('refuses siblings, strangers and unprovable requests', () => {
    expect(sameOrigin(h({ 'sec-fetch-site': 'same-site', origin: 'https://ks.example', host: 'ks.example' }))).toBe(false)
    expect(sameOrigin(h({ origin: 'https://evil.example', host: 'ks.example' }))).toBe(false)
    expect(sameOrigin(h({ origin: 'null', host: 'ks.example' }))).toBe(false)
    expect(sameOrigin(h({ host: 'ks.example' }))).toBe(false)
  })
})
