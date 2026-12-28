import { expect, it } from 'vitest'
import { csp, sites } from './csp'
it('names only the websites of a link', () => {
  expect(sites(['https://www.example.com', 'https://shop.example.org:8443', 'https://*.example.org'])).toBe('https://www.example.com https://shop.example.org:8443')
  expect(sites([])).toBe("'none'"); expect(sites(undefined)).toBe("'none'"); expect(sites(['*', "https://a.com; script-src *", 'http://a.com', "'self'", 5])).toBe("'none'")
  expect(csp(sites([]))).toContain("frame-ancestors 'none'")
})
it('runs no script that was written into a page', () => {
  expect(csp("'self'", 'abc')).toContain("script-src 'self' 'nonce-abc';"); expect(csp("'self'")).toContain("script-src 'self';"); expect(csp("'self'", 'abc')).not.toMatch(/script-src[^;]*unsafe/)
})
