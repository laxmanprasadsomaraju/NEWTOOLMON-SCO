import { afterEach, expect, test, vi } from 'vitest'
import { api } from './api'

afterEach(() => vi.unstubAllGlobals())
const pay = () => api.post('/documents/d1/payments', { amount: 5 }).catch((e: Error) => e)
test('a payment whose answer got lost is asked for again with the same key, a new one with its own', async () => {
  const keys: (string | undefined)[] = [], answers: (() => Promise<Response>)[] = [() => Promise.reject(new TypeError('lost')), async () => new Response('{}', { status: 504 }), async () => new Response('{}', { status: 200 }), async () => new Response('{}', { status: 200 })]
  vi.stubGlobal('fetch', (_: string, o: RequestInit) => { keys.push((o.headers as Record<string, string>)['idempotency-key']); return answers.shift()!() })
  for (let i = 0; i < 4; i++) await pay()
  expect(keys[0]).toBeTruthy(); expect(keys[1]).toBe(keys[0]); expect(keys[2]).toBe(keys[0]); expect(keys[3]).not.toBe(keys[0])
})
test('two clicks in the same moment are one payment, other requests carry no key', async () => {
  const keys: (string | undefined)[] = []; vi.stubGlobal('fetch', async (_: string, o: RequestInit) => { keys.push((o.headers as Record<string, string>)['idempotency-key']); return new Response('{}') })
  await Promise.all([pay(), pay()]); expect(keys[0]).toBe(keys[1]); await api.post('/tasks', { name: 'x' }); expect(keys[2]).toBeUndefined()
})
